//! Ideas: what a scorer made of a week of items under one interest. They
//! stay in kite: you read them here, and set aside the ones you're done with.
//! They stay in kite.

use axum::extract::{Path, Query, State};
use axum::routing::{self, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms};

/// An idea as an agent or the endpoint scorer hands it in.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewIdea {
    pub interest: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// The items it draws on, by id.
    #[serde(default)]
    pub items: Vec<i64>,
}

/// Which ideas to list.
pub const STATES: &[&str] = &["open", "dismissed", "all"];

/// The most an idea's title and body may hold.
pub const TITLE_MAX: usize = 200;
pub const BODY_MAX: usize = 8000;

/// The interest's best-scored items found since `since`, highest first:
/// what the ideas run reads.
pub fn week(
    c: &Connection,
    interest: &str,
    since: i64,
    limit: i64,
) -> rusqlite::Result<Vec<Value>> {
    c.prepare_cached(
        "SELECT i.id, i.title, i.link, i.kind, ii.score, ii.summary, ii.why, i.feedback,
                i.saved_at IS NOT NULL
         FROM item_interests ii JOIN items i ON i.id = ii.item_id
         WHERE ii.interest_id = ?1 AND ii.score IS NOT NULL AND i.found_at >= ?2
           AND i.hidden_at IS NULL
         ORDER BY ii.score DESC, i.id DESC LIMIT ?3",
    )?
    .query_map(params![interest, since, limit], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "title": r.get::<_, String>(1)?,
            "link": r.get::<_, String>(2)?,
            "kind": r.get::<_, String>(3)?,
            "score": r.get::<_, f64>(4)?,
            "summary": r.get::<_, Option<String>>(5)?,
            "why": r.get::<_, Option<String>>(6)?,
            "feedback": r.get::<_, i64>(7)?,
            "saved": r.get::<_, bool>(8)?,
        }))
    })?
    .collect()
}

/// Saves ideas, all or none, and returns their ids.
pub fn save(c: &mut Connection, ideas: &[NewIdea], by: &str, now: i64) -> anyhow::Result<Vec<i64>> {
    let tx = c.transaction()?;
    let mut ids = Vec::new();
    for (n, idea) in ideas.iter().enumerate() {
        let at = |m: String| anyhow::anyhow!("idea {}: {m}", n + 1);
        let title = idea.title.trim();
        if title.is_empty() || title.chars().count() > TITLE_MAX {
            return Err(at(format!("title needs 1 to {TITLE_MAX} characters")));
        }
        if idea.body.chars().count() > BODY_MAX {
            return Err(at(format!("body holds {BODY_MAX} characters at most")));
        }
        let known: bool = tx
            .query_row(
                "SELECT 1 FROM interests WHERE id = ?1",
                [&idea.interest],
                |_| Ok(true),
            )
            .optional()?
            .unwrap_or(false);
        if !known {
            return Err(at(format!("kite has no interest {:?}", idea.interest)));
        }
        for item in &idea.items {
            let found: bool = tx
                .query_row("SELECT 1 FROM items WHERE id = ?1", [item], |_| Ok(true))
                .optional()?
                .unwrap_or(false);
            if !found {
                return Err(at(format!("kite has no item {item}")));
            }
        }
        tx.execute(
            "INSERT INTO ideas (interest_id, title, body, items, made_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                idea.interest,
                title,
                idea.body.trim(),
                serde_json::to_string(&idea.items)?,
                by,
                now
            ],
        )?;
        ids.push(tx.last_insert_rowid());
    }
    tx.commit()?;
    Ok(ids)
}

const COLUMNS: &str = "d.id, d.interest_id, n.name, d.title, d.body, d.items, d.made_by,
    d.created_at, d.dismissed_at";

fn to_json(c: &Connection, r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let ids: Vec<i64> = serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default();
    let mut items = Vec::new();
    for id in ids {
        let row = c
            .query_row("SELECT title, link FROM items WHERE id = ?1", [id], |r| {
                Ok(json!({ "id": id, "title": r.get::<_, String>(0)?, "link": r.get::<_, String>(1)? }))
            })
            .optional()?;
        // An item pruned since stays out.
        items.extend(row);
    }
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "interest": { "id": r.get::<_, String>(1)?, "name": r.get::<_, Option<String>>(2)? },
        "title": r.get::<_, String>(3)?,
        "body": r.get::<_, String>(4)?,
        "items": items,
        "made_by": r.get::<_, String>(6)?,
        "created_at": r.get::<_, i64>(7)?,
        "dismissed_at": r.get::<_, Option<i64>>(8)?,
    }))
}

/// Ideas newest first, by state and interest.
pub fn list(
    c: &Connection,
    interest: Option<&str>,
    state: &str,
    limit: i64,
) -> rusqlite::Result<Vec<Value>> {
    let filter = match state {
        "open" => "d.dismissed_at IS NULL",
        "dismissed" => "d.dismissed_at IS NOT NULL",
        _ => "1",
    };
    let mut stmt = c.prepare(&format!(
        "SELECT {COLUMNS} FROM ideas d LEFT JOIN interests n ON n.id = d.interest_id
         WHERE {filter} AND (?1 IS NULL OR d.interest_id = ?1) ORDER BY d.id DESC LIMIT ?2"
    ))?;
    stmt.query_map(params![interest, limit.clamp(1, 500)], |r| to_json(c, r))?
        .collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Value>> {
    c.query_row(
        &format!("SELECT {COLUMNS} FROM ideas d LEFT JOIN interests n ON n.id = d.interest_id WHERE d.id = ?1"),
        [id],
        |r| to_json(c, r),
    )
    .optional()
}

/// Sets an idea aside, or brings it back.
pub fn dismiss(
    c: &Connection,
    id: i64,
    dismissed: bool,
    now: i64,
) -> rusqlite::Result<Option<Value>> {
    c.execute(
        "UPDATE ideas SET dismissed_at = ?2 WHERE id = ?1",
        params![id, dismissed.then_some(now)],
    )?;
    get(c, id)
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ideas", routing::get(list_route))
        .route(
            "/api/ideas/{id}/dismiss",
            post(dismiss_route).delete(undismiss_route),
        )
}

#[derive(Deserialize)]
struct ListQuery {
    interest: Option<String>,
    state: Option<String>,
    limit: Option<i64>,
}

async fn list_route(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let which = q.state.unwrap_or_else(|| "open".into());
    if !STATES.contains(&which.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "state is one of: {}",
            STATES.join(", ")
        )));
    }
    let ideas = state
        .db
        .call(move |c| {
            Ok(list(
                c,
                q.interest.as_deref(),
                &which,
                q.limit.unwrap_or(100),
            )?)
        })
        .await?;
    Ok(Json(json!({ "ideas": ideas })))
}

/// Sets an idea aside (`on`) or brings it back, and returns it.
pub async fn set_dismissed(state: &AppState, id: i64, on: bool) -> ApiResult<Value> {
    state
        .db
        .call(move |c| Ok(dismiss(c, id, on, now_ms())?))
        .await?
        .ok_or_else(|| ApiError::NotFound("no such idea".into()))
}

async fn dismiss_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    Ok(Json(set_dismissed(&state, id, true).await?))
}

async fn undismiss_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    Ok(Json(set_dismissed(&state, id, false).await?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    pub(crate) async fn app_with_idea() -> (TestApp, i64) {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name) VALUES ('rust', 'Rust');
                 INSERT INTO items (id, url, link, title, kind, found_at) VALUES (1, 'u1', 'https://a.example/1', 'Rust 2024', 'rss', 1)",
            )
            .unwrap();
            let idea = NewIdea { interest: "rust".into(), title: " Try the new edition ".into(), body: "Port the parser.".into(), items: vec![1] };
            save(c, &[idea], "agent", 2).unwrap();
        })
        .await;
        (app, 1)
    }

    #[tokio::test]
    async fn ideas_are_kept_listed_and_set_aside() {
        let (app, id) = app_with_idea().await;
        let (_, body) = app.request(Method::GET, "/api/ideas", None).await;
        let idea = &body["ideas"][0];
        assert_eq!(idea["title"], "Try the new edition");
        assert_eq!(idea["interest"]["name"], "Rust");
        assert_eq!(idea["items"][0]["title"], "Rust 2024");
        let (status, _) = app
            .request(Method::POST, &format!("/api/ideas/{id}/dismiss"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = app.request(Method::GET, "/api/ideas", None).await;
        assert_eq!(body["ideas"].as_array().unwrap().len(), 0);
        let (_, body) = app
            .request(Method::GET, "/api/ideas?state=dismissed", None)
            .await;
        assert_eq!(body["ideas"].as_array().unwrap().len(), 1);
        app.state_db(|c| {
            let bad = NewIdea {
                interest: "nope".into(),
                title: "x".into(),
                body: String::new(),
                items: vec![],
            };
            assert_eq!(
                save(c, &[bad], "a", 1).unwrap_err().to_string(),
                "idea 1: kite has no interest \"nope\""
            );
            let bad = NewIdea {
                interest: "rust".into(),
                title: "x".into(),
                body: String::new(),
                items: vec![9],
            };
            assert!(save(c, &[bad], "a", 1).is_err());
        })
        .await;
    }
}
