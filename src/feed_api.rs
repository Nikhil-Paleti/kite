//! The app's view of items: Today, per interest, Hacker News, research,
//! YouTube and saved, plus marking an item read, saved, hidden or thumbed.

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::items::{self, Mark};
use crate::{AppState, now_ms, settings};

/// The views the app shows.
const ARXIV: &str = "https://arxiv.org/";
const YOUTUBE: &str = "https://youtube.com/";

pub const VIEWS: &[&str] = &[
    "today", "interest", "hn", "arxiv", "hf", "blogs", "research", "youtube", "saved", "all",
];

#[derive(Debug, Default, Deserialize)]
pub struct FeedQuery {
    pub view: Option<String>,
    pub interest: Option<String>,
    /// Only items with an id below this, for paging back.
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

/// Today: items found in the last `feed.today_hours` that scored at least
/// `feed.min_score` under some interest, best first. With scoring off,
/// everything filed under an interest, newest first.
pub fn today(c: &Connection, limit: i64) -> rusqlite::Result<Vec<Value>> {
    let hours = settings::int(c, "feed.today_hours")?;
    let min = settings::int(c, "feed.min_score")? as f64;
    let off = settings::text(c, "scoring.mode")? == "off";
    let since = now_ms() - hours * 3_600_000;
    let sql = if off {
        "SELECT i.id FROM items i
         WHERE i.hidden_at IS NULL AND i.found_at >= ?1
           AND EXISTS (SELECT 1 FROM item_interests x WHERE x.item_id = i.id)
           AND ?2 = ?2
         ORDER BY i.id DESC LIMIT ?3"
    } else {
        "SELECT i.id FROM items i JOIN item_interests x ON x.item_id = i.id
         WHERE i.hidden_at IS NULL AND i.found_at >= ?1
         GROUP BY i.id HAVING max(x.score) >= ?2
         ORDER BY max(x.score) DESC, i.id DESC LIMIT ?3"
    };
    let ids: Vec<i64> = c
        .prepare(sql)?
        .query_map(params![since, min, limit], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter()
        .filter_map(|id| items::get(c, id).transpose())
        .collect()
}

pub fn view(c: &Connection, q: &FeedQuery) -> Result<Vec<Value>, String> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut query = items::Query {
        state: "all".into(),
        before: q.before,
        limit,
        ..items::Query::default()
    };
    match q.view.as_deref().unwrap_or("today") {
        "today" => return today(c, limit).map_err(|e| e.to_string()),
        "interest" => {
            query.interest = Some(
                q.interest
                    .clone()
                    .ok_or("the interest view needs interest")?,
            );
        }
        "hn" => query.kinds = vec!["hn_front".into(), "hn_search".into()],
        // Hugging Face papers fold to arXiv addresses too, so each view goes
        // by the kind of source that found the item first.
        "arxiv" => {
            query.kinds = vec!["rss".into()];
            query.url_prefix = Some(ARXIV.into());
        }
        "hf" => query.kinds = vec!["hf_papers".into()],
        "blogs" => {
            query.kinds = vec!["rss".into()];
            query.url_not = vec![ARXIV.into(), YOUTUBE.into()];
        }
        // Every paper, however found: kept for old links.
        "research" => query.url_prefix = Some(ARXIV.into()),
        "youtube" => query.url_prefix = Some(YOUTUBE.into()),
        "saved" => query.state = "saved".into(),
        "all" => {}
        other => {
            return Err(format!(
                "kite has no view {other:?}; it has {}",
                VIEWS.join(", ")
            ));
        }
    }
    items::list(c, &query).map_err(|e| e.to_string())
}

/// Per interest switched on: what's unread, for the sidebar; and totals.
pub fn counts(c: &Connection) -> rusqlite::Result<Value> {
    let interests: Vec<Value> = c
        .prepare(
            "SELECT n.id, n.name,
                (SELECT count(*) FROM item_interests x JOIN items i ON i.id = x.item_id
                 WHERE x.interest_id = n.id AND i.hidden_at IS NULL AND i.read_at IS NULL)
             FROM interests n WHERE n.gone = 0 AND n.enabled = 1
             ORDER BY n.origin = 'kite', n.position, n.name COLLATE NOCASE",
        )?
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "unread": r.get::<_, i64>(2)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let saved: i64 = c.query_row(
        "SELECT count(*) FROM items WHERE saved_at IS NOT NULL AND hidden_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let ideas: i64 = c.query_row(
        "SELECT count(*) FROM ideas WHERE dismissed_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(json!({ "interests": interests, "saved": saved, "open_ideas": ideas }))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/feed", get(feed))
        .route("/api/feed/counts", get(feed_counts))
        .route("/api/items/{id}", get(one).patch(patch))
}

async fn feed(State(state): State<AppState>, Query(q): Query<FeedQuery>) -> ApiResult<Json<Value>> {
    let found = state
        .db
        .call(move |c| Ok(view(c, &q)))
        .await?
        .map_err(ApiError::BadRequest)?;
    Ok(Json(json!({ "items": found })))
}

async fn feed_counts(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(state.db.call(|c| Ok(counts(c)?)).await?))
}

async fn one(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    state
        .db
        .call(move |c| Ok(items::get(c, id)?))
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("no such item".into()))
}

async fn patch(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(m): Json<Mark>,
) -> ApiResult<Json<Value>> {
    let now = now_ms();
    state
        .db
        .call(move |c| Ok(items::mark(c, id, &m, now)))
        .await?
        .map_err(|e| ApiError::BadRequest(e.to_string()))?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("no such item".into()))
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    async fn app() -> TestApp {
        let app = TestApp::new().await;
        let now = crate::now_ms();
        app.state_db(move |c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, state, synced_at) VALUES ('ml', 'ML', 'active', 0);",
            )
            .unwrap();
            for (id, url, kind, score, age_h) in [
                (1, "https://arxiv.org/abs/2401.1", "hf_papers", Some(9.0), 1),
                (2, "https://youtube.com/watch?v=a", "youtube_search", Some(6.0), 2),
                (3, "https://news.example/x", "hn_front", Some(3.0), 3),
                (4, "https://old.example/y", "rss", Some(10.0), 48),
                (5, "https://new.example/z", "rss", None, 1),
            ] {
                c.execute(
                    "INSERT INTO items (id, url, link, title, kind, found_at) VALUES (?1, ?2, ?2, ?2, ?3, ?4)",
                    rusqlite::params![id, url, kind, now - age_h * 3_600_000],
                )
                .unwrap();
                c.execute(
                    "INSERT INTO item_interests (item_id, interest_id, score) VALUES (?1, 'ml', ?2)",
                    rusqlite::params![id, score],
                )
                .unwrap();
            }
        })
        .await;
        app
    }

    async fn ids(app: &TestApp, query: &str) -> Vec<i64> {
        let (status, body) = app
            .request(Method::GET, &format!("/api/feed{query}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_i64().unwrap())
            .collect()
    }

    #[tokio::test]
    async fn views() {
        let app = app().await;
        // A paper from an arXiv feed, filed nowhere, from two days ago.
        app.state_db(|c| {
            c.execute(
                "INSERT INTO items (id, url, link, title, kind, found_at)
                 VALUES (6, 'https://arxiv.org/abs/2401.2', 'a', 'a', 'rss', ?1)",
                [crate::now_ms() - 48 * 3_600_000],
            )
            .unwrap();
        })
        .await;
        assert_eq!(
            ids(&app, "").await,
            [1, 2],
            "today: recent, at least 5, best first"
        );
        assert_eq!(ids(&app, "?view=research").await, [6, 1]);
        assert_eq!(ids(&app, "?view=arxiv").await, [6]);
        assert_eq!(ids(&app, "?view=hf").await, [1]);
        assert_eq!(ids(&app, "?view=blogs").await, [5, 4]);
        assert_eq!(ids(&app, "?view=youtube").await, [2]);
        assert_eq!(ids(&app, "?view=hn").await, [3]);
        assert_eq!(
            ids(&app, "?view=interest&interest=ml").await,
            [5, 4, 3, 2, 1]
        );
        assert_eq!(
            ids(&app, "?view=interest&interest=ml&before=3&limit=1").await,
            [2]
        );
        let (status, _) = app.request(Method::GET, "/api/feed?view=nope", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({"scoring.mode": "off"})),
        )
        .await;
        assert_eq!(
            ids(&app, "").await,
            [5, 3, 2, 1],
            "scoring off: everything recent"
        );
    }

    #[tokio::test]
    async fn marks_and_counts() {
        let app = app().await;
        let (status, item) = app
            .request(
                Method::PATCH,
                "/api/items/1",
                Some(json!({"saved": true, "read": true, "feedback": 1})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
        assert_eq!(
            (item["saved"].clone(), item["read"].clone()),
            (json!(true), json!(true))
        );
        let (status, _) = app
            .request(Method::PATCH, "/api/items/1", Some(json!({"feedback": 3})))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = app
            .request(Method::PATCH, "/api/items/99", Some(json!({"read": true})))
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        app.request(Method::PATCH, "/api/items/2", Some(json!({"hidden": true})))
            .await;
        assert_eq!(ids(&app, "?view=saved").await, [1]);
        let (_, counts): (_, Value) = app.request(Method::GET, "/api/feed/counts", None).await;
        assert_eq!(
            counts["interests"][0]["unread"], 3,
            "5 items, 1 read, 1 hidden"
        );
        assert_eq!(counts["saved"], 1);
        let (_, item) = app.request(Method::GET, "/api/items/1", None).await;
        assert_eq!(item["feedback"], 1);
    }
}
