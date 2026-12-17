//! Ideas: what a scorer made of a week of items under one interest. Kept in
//! kite until you send one to slate as a task (with `slate.write_token`) or
//! set it aside.

use std::time::Duration;

use anyhow::{Context, bail};
use axum::extract::{Path, Query, State};
use axum::routing::{self, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms, settings};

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
pub const STATES: &[&str] = &["open", "sent", "dismissed", "all"];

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
    d.created_at, d.task, d.sent_at, d.dismissed_at";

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
        "task": r.get::<_, Option<String>>(8)?,
        "sent_at": r.get::<_, Option<i64>>(9)?,
        "dismissed_at": r.get::<_, Option<i64>>(10)?,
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
        "open" => "d.sent_at IS NULL AND d.dismissed_at IS NULL",
        "sent" => "d.sent_at IS NOT NULL",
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

/// Sends an idea to slate as a task in `slate.ideas_space`, or the
/// interest's first space, tied to the interest. Returns the idea as it now
/// stands, with the task's identifier.
pub async fn send(state: &AppState, id: i64) -> anyhow::Result<Value> {
    let (idea, url, token, space, spaces, timeout) = state
        .db
        .call(move |c| {
            let Some(idea) = get(c, id)? else {
                return Ok(None);
            };
            let spaces: Option<String> = c
                .query_row(
                    "SELECT spaces FROM interests WHERE id = ?1",
                    [idea["interest"]["id"].as_str().unwrap_or_default()],
                    |r| r.get(0),
                )
                .optional()?;
            let spaces: Vec<String> = spaces
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            Ok(Some((
                idea,
                settings::text(c, "slate.url")?,
                settings::text(c, "slate.write_token")?,
                settings::text(c, "slate.ideas_space")?,
                spaces,
                settings::int(c, "http.timeout_seconds")?,
            )))
        })
        .await?
        .with_context(|| format!("kite has no idea {id}"))?;
    if let Some(task) = idea["task"].as_str() {
        bail!("this idea is already slate task {task}");
    }
    if url.is_empty() {
        bail!("set slate.url to send ideas to slate");
    }
    if token.is_empty() {
        bail!("set slate.write_token to a read-write token for slate to send ideas there");
    }
    let key = if space.trim().is_empty() {
        spaces
            .first()
            .cloned()
            .context("the interest has no space in slate; set slate.ideas_space")?
    } else {
        space.trim().to_owned()
    };
    let base = url.trim_end_matches('/');
    let timeout = Duration::from_secs(timeout.max(1) as u64);
    let answer = |res: reqwest::Response| async move {
        match res.status().as_u16() {
            200 | 201 => Ok(res
                .json::<Value>()
                .await
                .context("slate's answer wasn't JSON")?),
            401 => bail!("slate didn't accept the token: check slate.write_token"),
            403 => bail!("slate refused the token: it may be read-only or revoked"),
            code => {
                let text = res.text().await.unwrap_or_default();
                bail!("slate answered {code}: {}", crate::feed::clip(&text, 200))
            }
        }
    };
    let listing = answer(
        state
            .http
            .get(format!("{base}/api/spaces"))
            .bearer_auth(&token)
            .timeout(timeout)
            .send()
            .await
            .with_context(|| format!("couldn't reach slate at {base}"))?,
    )
    .await?;
    let space_id = listing["spaces"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| {
            s["key"]
                .as_str()
                .is_some_and(|k| k.eq_ignore_ascii_case(&key))
        })
        .and_then(|s| s["id"].as_str())
        .with_context(|| format!("slate has no space {key}"))?
        .to_owned();
    let mut description = idea["body"].as_str().unwrap_or_default().to_owned();
    let items = idea["items"].as_array().cloned().unwrap_or_default();
    if !items.is_empty() {
        description.push_str("\n\nFrom kite:");
        for i in &items {
            description.push_str(&format!(
                "\n- [{}]({})",
                i["title"].as_str().unwrap_or_default(),
                i["link"].as_str().unwrap_or_default()
            ));
        }
    }
    let task = answer(
        state
            .http
            .post(format!("{base}/api/tasks"))
            .bearer_auth(&token)
            .timeout(timeout)
            .json(&json!({
                "space_id": space_id,
                "title": idea["title"],
                "description": description.trim(),
                "interest_id": idea["interest"]["id"],
            }))
            .send()
            .await
            .with_context(|| format!("couldn't reach slate at {base}"))?,
    )
    .await?;
    let name = task["identifier"]
        .as_str()
        .or(task["id"].as_str())
        .context("slate didn't say which task it made")?
        .to_owned();
    let now = now_ms();
    Ok(state
        .db
        .call(move |c| {
            c.execute(
                "UPDATE ideas SET task = ?2, sent_at = ?3 WHERE id = ?1",
                params![id, name, now],
            )?;
            Ok(get(c, id)?)
        })
        .await?
        .unwrap_or_default())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ideas", routing::get(list_route))
        .route("/api/ideas/{id}/send", post(send_route))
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

async fn send_route(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    send(&state, id)
        .await
        .map(Json)
        .map_err(|e| ApiError::BadRequest(format!("{e:#}")))
}

async fn set_dismissed(state: AppState, id: i64, on: bool) -> ApiResult<Json<Value>> {
    state
        .db
        .call(move |c| Ok(dismiss(c, id, on, now_ms())?))
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("no such idea".into()))
}

async fn dismiss_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    set_dismissed(state, id, true).await
}

async fn undismiss_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    set_dismissed(state, id, false).await
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{HeaderMap, Method, StatusCode};
    use axum::response::IntoResponse;
    use std::sync::{Arc, Mutex};

    /// A stand-in for slate that lists spaces and takes tasks with one
    /// token, keeping what it was sent.
    pub(crate) async fn fake_slate(token: &'static str) -> (String, Arc<Mutex<Vec<Value>>>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let kept = sent.clone();
        let ok = move |h: &HeaderMap| {
            h.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {token}"))
        };
        let app = Router::new()
            .route(
                "/api/spaces",
                routing::get(move |h: HeaderMap| async move {
                    if !ok(&h) {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    Json(json!({"spaces": [{"id": "s-per", "key": "PER"}, {"id": "s-wrk", "key": "WRK"}]}))
                        .into_response()
                }),
            )
            .route(
                "/api/tasks",
                post(move |h: HeaderMap, Json(body): Json<Value>| async move {
                    if !ok(&h) {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    kept.lock().unwrap().push(body);
                    (StatusCode::CREATED, Json(json!({"id": "t1", "identifier": "WRK-7"}))).into_response()
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), sent)
    }

    pub(crate) async fn app_with_idea() -> (TestApp, i64) {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, state, spaces, synced_at) VALUES ('rust', 'Rust', 'active', '[\"WRK\"]', 0);
                 INSERT INTO items (id, url, link, title, kind, found_at) VALUES (1, 'u1', 'https://a.example/1', 'Rust 2024', 'rss', 1)",
            )
            .unwrap();
            let idea = NewIdea { interest: "rust".into(), title: " Try the new edition ".into(), body: "Port slate.".into(), items: vec![1] };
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

    #[tokio::test]
    async fn sends_an_idea_to_slate_once() {
        let (app, id) = app_with_idea().await;
        let send = format!("/api/ideas/{id}/send");
        let (status, body) = app.request(Method::POST, &send, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body["error"]["message"],
            "set slate.url to send ideas to slate"
        );

        let (url, sent) = fake_slate("tok-rw").await;
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({"slate.url": url, "slate.write_token": "tok-rw"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = app.request(Method::POST, &send, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["task"], "WRK-7");
        let task = sent.lock().unwrap()[0].clone();
        assert_eq!(task["space_id"], "s-wrk", "the interest's first space");
        assert_eq!(task["interest_id"], "rust");
        assert_eq!(
            task["description"],
            "Port slate.\n\nFrom kite:\n- [Rust 2024](https://a.example/1)"
        );
        let (status, body) = app.request(Method::POST, &send, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body["error"]["message"],
            "this idea is already slate task WRK-7"
        );
    }
}
