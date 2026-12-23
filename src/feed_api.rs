//! The app's view of items: Today, per interest, saved and all (with
//! filters), plus marking an item read, saved, hidden or thumbed.

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::items::{self, Mark};
use crate::{AppState, now_ms, settings};

/// The views the app shows.
pub const VIEWS: &[&str] = &["today", "interest", "saved", "all"];

#[derive(Debug, Default, Deserialize)]
pub struct FeedQuery {
    pub view: Option<String>,
    pub interest: Option<String>,
    /// All only: items this source found first.
    pub source: Option<i64>,
    /// All only: analyzed items (`true`) or ones not analyzed yet (`false`).
    pub analyzed: Option<bool>,
    /// Only items with an id below this, for paging back.
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

/// How much each interest that's on counts in Today, by its rank: 1 for
/// the first, falling evenly to `1 - percent/100` for the last.
pub fn rank_weights(c: &Connection) -> rusqlite::Result<HashMap<String, f64>> {
    let percent = settings::int(c, "feed.rank_weight_percent")? as f64;
    let on: Vec<String> = crate::interests::list(c)?
        .into_iter()
        .filter(|i| i["on"] == true)
        .filter_map(|i| i["id"].as_str().map(str::to_owned))
        .collect();
    let last = on.len().saturating_sub(1).max(1) as f64;
    Ok(on
        .into_iter()
        .enumerate()
        .map(|(n, id)| (id, 1.0 - percent / 100.0 * n as f64 / last))
        .collect())
}

/// Today: items found in the last `feed.today_hours` that scored at least
/// `feed.min_score` under an interest that's on, best first, where an
/// item's score under each interest is weighed by that interest's rank
/// (`feed.rank_weight_percent`). Items not analyzed yet are in [`waiting`].
pub fn today(c: &Connection, limit: i64) -> rusqlite::Result<Vec<Value>> {
    let hours = settings::int(c, "feed.today_hours")?;
    let min = settings::int(c, "feed.min_score")? as f64;
    let since = now_ms() - hours * 3_600_000;
    let weights = rank_weights(c)?;
    let mut best: HashMap<i64, f64> = HashMap::new();
    let mut rows = c.prepare(&format!(
        "SELECT i.id, x.interest_id, x.score FROM items i
         JOIN item_interests x ON x.item_id = i.id {ON}
         WHERE i.hidden_at IS NULL AND i.found_at >= ?1 AND x.score >= ?2"
    ))?;
    let found = rows.query_map(params![since, min], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, f64>(2)?,
        ))
    })?;
    for row in found {
        let (id, interest, score) = row?;
        let weighed = score * weights.get(&interest).copied().unwrap_or(1.0);
        let at = best.entry(id).or_insert(weighed);
        *at = at.max(weighed);
    }
    let mut ranked: Vec<(i64, f64)> = best.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
    ranked
        .into_iter()
        .take(limit.max(0) as usize)
        .filter_map(|(id, _)| items::get(c, id).transpose())
        .collect()
}

/// Only rows under interests that are on.
const ON: &str = "JOIN interests n ON n.id = x.interest_id AND n.enabled = 1 AND n.gone = 0";

/// Items filed under an interest that's on and not analyzed under any
/// interest yet, newest first: how many there are, the newest `limit`, and
/// why they wait. `why` is `none` when nothing analyzes (no API set and
/// nothing analyzed in the last day), `limit` when the API used up today's
/// `analysis.daily_items`, and `queued` otherwise.
pub fn waiting(c: &Connection, limit: i64) -> rusqlite::Result<Value> {
    let not_analyzed = "i.hidden_at IS NULL AND NOT EXISTS (
        SELECT 1 FROM item_interests y WHERE y.item_id = i.id AND y.score IS NOT NULL)";
    let count: i64 = c.query_row(
        &format!(
            "SELECT count(DISTINCT i.id) FROM items i JOIN item_interests x ON x.item_id = i.id {ON}
             WHERE {not_analyzed}"
        ),
        [],
        |r| r.get(0),
    )?;
    let ids: Vec<i64> = c
        .prepare(&format!(
            "SELECT DISTINCT i.id FROM items i JOIN item_interests x ON x.item_id = i.id {ON}
             WHERE {not_analyzed} ORDER BY i.id DESC LIMIT ?1"
        ))?
        .query_map([limit], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let found: Vec<Value> = ids
        .into_iter()
        .filter_map(|id| items::get(c, id).transpose())
        .collect::<Result<_, _>>()?;
    let api = crate::analyzer::status(c)?;
    let lately: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM item_interests WHERE scored_at >= ?1)",
        [now_ms() - 86_400_000],
        |r| r.get(0),
    )?;
    let why = if api["ready"] == true {
        if api["items_today"].as_i64() >= api["daily_items"].as_i64() {
            "limit"
        } else {
            "queued"
        }
    } else if lately {
        "queued"
    } else {
        "none"
    };
    Ok(json!({
        "count": count,
        "items": found,
        "why": why,
        "daily_items": api["daily_items"],
    }))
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
        "saved" => query.state = "saved".into(),
        "all" => {
            query.interest = q.interest.clone();
            query.source = q.source;
            query.analyzed = q.analyzed;
        }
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
             ORDER BY n.rank, n.name COLLATE NOCASE",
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
    Ok(Json(read(&state, q).await?))
}

/// A view of the feed as the app shows it: its items and, for Today, the
/// items still waiting to be analyzed.
pub async fn read(state: &AppState, q: FeedQuery) -> ApiResult<Value> {
    let today = q.view.as_deref().unwrap_or("today") == "today";
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let (found, waiting) = state
        .db
        .call(move |c| {
            let found = view(c, &q);
            let waiting = if today {
                Some(waiting(c, limit)?)
            } else {
                None
            };
            Ok((found, waiting))
        })
        .await?;
    let mut body = json!({ "items": found.map_err(ApiError::BadRequest)? });
    if let Some(w) = waiting {
        body["waiting"] = w;
    }
    Ok(body)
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
                "INSERT INTO interests (id, name) VALUES ('ml', 'ML');",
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
    async fn today_weighs_items_by_the_rank_of_their_interest() {
        let app = TestApp::new().await;
        let now = crate::now_ms();
        app.state_db(move |c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, rank, enabled) VALUES
                     ('top', 'Top', 1, 1), ('low', 'Low', 2, 1), ('off', 'Off', 3, 0);",
            )
            .unwrap();
            for (id, interest, score) in [(10, "low", 8.0), (11, "top", 7.0), (12, "off", 9.0)] {
                c.execute(
                    "INSERT INTO items (id, url, link, title, kind, found_at) VALUES (?1, ?1, ?1, ?1, 'rss', ?2)",
                    rusqlite::params![id, now],
                )
                .unwrap();
                c.execute(
                    "INSERT INTO item_interests (item_id, interest_id, score) VALUES (?1, ?2, ?3)",
                    rusqlite::params![id, interest, score],
                )
                .unwrap();
            }
        })
        .await;
        assert_eq!(
            ids(&app, "").await,
            [11, 10],
            "at 30%, 7 under the top interest beats 8 under the last; off is left out"
        );
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({"feed.rank_weight_percent": 0})),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&app, "").await, [10, 11], "at 0%, score alone");
    }

    #[tokio::test]
    async fn views() {
        let app = app().await;
        // A paper from an arXiv feed, filed nowhere, from two days ago.
        app.state_db(|c| {
            c.execute(
                "INSERT INTO sources (id, kind, name, config, every_minutes, next_at, created_at) VALUES (7, 'rss', 'arXiv', '{}', 60, 0, 0)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO items (id, url, link, title, kind, found_at, source_id)
                 VALUES (6, 'https://arxiv.org/abs/2401.2', 'a', 'a', 'rss', ?1, 7)",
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
        assert_eq!(ids(&app, "?view=all").await, [6, 5, 4, 3, 2, 1]);
        assert_eq!(ids(&app, "?view=all&source=7").await, [6]);
        assert_eq!(ids(&app, "?view=all&interest=ml").await, [5, 4, 3, 2, 1]);
        assert_eq!(ids(&app, "?view=all&analyzed=true").await, [4, 3, 2, 1]);
        assert_eq!(ids(&app, "?view=all&analyzed=false&interest=ml").await, [5]);
        let (status, _) = app.request(Method::GET, "/api/feed?view=hn", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "per-source views are gone");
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
    }

    #[tokio::test]
    async fn today_lists_what_waits_to_be_analyzed() {
        let app = app().await;
        let (_, body) = app.request(Method::GET, "/api/feed", None).await;
        assert_eq!(body["waiting"]["count"], 1);
        assert_eq!(body["waiting"]["items"][0]["id"], 5);
        assert_eq!(
            body["waiting"]["why"], "none",
            "no API and nothing analyzed lately"
        );
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({"analysis.endpoint_url": "https://llm.example/v1"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = app.request(Method::GET, "/api/feed?view=today", None).await;
        assert_eq!(body["waiting"]["why"], "queued");
        app.state_db(|c| {
            crate::quota::take(c, "analysis.items", 300, 300).unwrap();
        })
        .await;
        let (_, body) = app.request(Method::GET, "/api/feed", None).await;
        assert_eq!(
            body["waiting"]["why"], "limit",
            "today's analysis is used up"
        );
        let (_, body) = app.request(Method::GET, "/api/feed?view=all", None).await;
        assert!(body.get("waiting").is_none(), "only Today says what waits");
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
