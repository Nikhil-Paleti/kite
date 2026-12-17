//! Your interests in kite: the ones read from slate and the ones you add
//! here, each switched on or off. kite fetches, scores and makes ideas only
//! for the ones switched on.
//!
//! `POST /api/interests` adds one in kite (`{"name", "why"}`).
//! `PATCH /api/interests/{id}` switches one on or off (`{"on": bool}`), and
//! for one added in kite also changes its name or why.
//! `DELETE /api/interests/{id}` removes one added in kite. Like an interest
//! slate stops listing, it's kept out of sight, not deleted, so what kite
//! found for it isn't orphaned.

use axum::extract::{Path, State};
use axum::routing::patch;
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms};

/// Longest name and why kite takes, in characters.
const MAX_NAME: usize = 80;
const MAX_WHY: usize = 2000;

fn clean_name(name: &str) -> Result<String, ApiError> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(ApiError::BadRequest("give the interest a name".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(ApiError::BadRequest(format!(
            "a name is at most {MAX_NAME} characters"
        )));
    }
    Ok(name)
}

fn clean_why(why: &str) -> Result<String, ApiError> {
    let why = why.trim().to_owned();
    if why.chars().count() > MAX_WHY {
        return Err(ApiError::BadRequest(format!(
            "why is at most {MAX_WHY} characters"
        )));
    }
    Ok(why)
}

/// Another interest in sight with this name, ignoring case.
fn taken(c: &Connection, name: &str, except: &str) -> rusqlite::Result<bool> {
    Ok(c.query_row(
        "SELECT 1 FROM interests WHERE gone = 0 AND id != ?2 AND name = ?1 COLLATE NOCASE",
        params![name, except],
        |_| Ok(()),
    )
    .optional()?
    .is_some())
}

/// Where an interest came from (`slate` or `kite`), if kite has it in sight.
fn origin(c: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT origin FROM interests WHERE id = ?1 AND gone = 0",
        [id],
        |r| r.get(0),
    )
    .optional()
}

/// One interest as `GET /api/interests` shows it.
fn one(c: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    Ok(crate::slate::list(c)?.into_iter().find(|i| i["id"] == id))
}

/// Adds an interest in kite, switched on. Returns its id.
pub fn add(c: &Connection, name: &str, why: &str, now: i64) -> Result<String, ApiError> {
    let name = clean_name(name)?;
    let why = clean_why(why)?;
    if taken(c, &name, "")? {
        return Err(ApiError::BadRequest(format!(
            "you already have an interest named {name}"
        )));
    }
    let mut n = now;
    let id = loop {
        let id = format!("kite-{n:x}");
        let used = c
            .query_row("SELECT 1 FROM interests WHERE id = ?1", [&id], |_| Ok(()))
            .optional()?
            .is_some();
        if !used {
            break id;
        }
        n += 1;
    };
    c.execute(
        "INSERT INTO interests (id, name, why, state, synced_at, origin, enabled)
         VALUES (?1, ?2, ?3, 'active', ?4, 'kite', 1)",
        params![id, name, why, now],
    )?;
    Ok(id)
}

#[derive(Deserialize)]
pub(crate) struct New {
    name: String,
    #[serde(default)]
    why: String,
}

#[derive(Deserialize)]
struct Change {
    on: Option<bool>,
    name: Option<String>,
    why: Option<String>,
}

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/interests/{id}",
        patch(change_route).delete(remove_route),
    )
}

fn missing() -> ApiError {
    ApiError::NotFound("kite has no such interest".into())
}

pub(crate) async fn add_route(
    State(state): State<AppState>,
    Json(body): Json<New>,
) -> ApiResult<Json<Value>> {
    let got = state
        .db
        .call(move |c| {
            Ok(match add(c, &body.name, &body.why, now_ms()) {
                Ok(id) => Ok(one(c, &id)?.unwrap_or_default()),
                Err(e) => Err(e),
            })
        })
        .await??;
    Ok(Json(got))
}

async fn change_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Change>,
) -> ApiResult<Json<Value>> {
    let got = state
        .db
        .call(move |c| {
            let Some(from) = origin(c, &id)? else {
                return Ok(Err(missing()));
            };
            if from != "kite" && (body.name.is_some() || body.why.is_some()) {
                return Ok(Err(ApiError::BadRequest(
                    "this interest comes from slate: change its name or why there".into(),
                )));
            }
            let name = match body.name.as_deref().map(clean_name).transpose() {
                Ok(n) => n,
                Err(e) => return Ok(Err(e)),
            };
            let why = match body.why.as_deref().map(clean_why).transpose() {
                Ok(w) => w,
                Err(e) => return Ok(Err(e)),
            };
            if let Some(name) = &name
                && taken(c, name, &id)?
            {
                return Ok(Err(ApiError::BadRequest(format!(
                    "you already have an interest named {name}"
                ))));
            }
            let tx = c.transaction()?;
            if let Some(on) = body.on {
                tx.execute(
                    "UPDATE interests SET enabled = ?2 WHERE id = ?1",
                    params![id, on],
                )?;
            }
            if let Some(name) = name {
                tx.execute(
                    "UPDATE interests SET name = ?2 WHERE id = ?1",
                    params![id, name],
                )?;
            }
            if let Some(why) = why {
                tx.execute(
                    "UPDATE interests SET why = ?2 WHERE id = ?1",
                    params![id, why],
                )?;
            }
            tx.commit()?;
            Ok(Ok(one(c, &id)?.unwrap_or_default()))
        })
        .await??;
    Ok(Json(got))
}

async fn remove_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    state
        .db
        .call(move |c| {
            match origin(c, &id)?.as_deref() {
                None => return Ok(Err(missing())),
                Some("kite") => {}
                Some(_) => {
                    return Ok(Err(ApiError::BadRequest(
                        "this interest comes from slate: switch it off here, or remove it in slate"
                            .into(),
                    )));
                }
            }
            c.execute("UPDATE interests SET gone = 1 WHERE id = ?1", [&id])?;
            Ok(Ok(serde_json::json!({ "id": id, "removed": true })))
        })
        .await?
        .map(Json)
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    async fn app() -> TestApp {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, state, synced_at, enabled) VALUES
                    ('rust', 'Rust', 'active', 0, 1)",
            )
            .unwrap();
        })
        .await;
        app
    }

    #[tokio::test]
    async fn adds_changes_and_removes_its_own_interests() {
        let app = app().await;
        let (status, body) = app
            .request(
                Method::POST,
                "/api/interests",
                Some(json!({"name": "  Bread   baking ", "why": "weekends"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["name"], "Bread baking");
        assert_eq!(body["from"], "kite");
        assert_eq!(body["on"], true);
        let id = body["id"].as_str().unwrap().to_owned();

        let (status, body) = app
            .request(
                Method::POST,
                "/api/interests",
                Some(json!({"name": "rust"})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body["error"]["message"],
            "you already have an interest named rust"
        );

        let at = format!("/api/interests/{id}");
        let (status, body) = app
            .request(
                Method::PATCH,
                &at,
                Some(json!({"on": false, "name": "Sourdough"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            (body["on"].clone(), body["name"].clone()),
            (json!(false), json!("Sourdough"))
        );

        let (status, _) = app.request(Method::DELETE, &at, None).await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = app.request(Method::GET, "/api/interests", None).await;
        let names: Vec<_> = body["interests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].clone())
            .collect();
        assert_eq!(names, [json!("Rust")]);
        let (status, _) = app.request(Method::DELETE, &at, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn slate_interests_only_switch() {
        let app = app().await;
        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/interests/rust",
                Some(json!({"on": false})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["on"], false);
        assert_eq!(body["from"], "slate");
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/interests/rust",
                Some(json!({"name": "Go"})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = app
            .request(Method::DELETE, "/api/interests/rust", None)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/interests/nope",
                Some(json!({"on": true})),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
