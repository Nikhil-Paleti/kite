//! Your interests, kept in kite, in the order you rank them, each with why
//! it matters to you and switched on or off. kite fetches, scores and makes
//! ideas only for the ones switched on, and weighs them by rank.
//!
//! `GET /api/interests` lists them, first-ranked first.
//! `POST /api/interests` adds one (`{"name", "why"}`, both needed) at the
//! bottom.
//! `PATCH /api/interests/{id}` switches one on or off (`{"on": bool}`) or
//! changes its name or why.
//! `PUT /api/interests/order` ranks them (`{"ids": [...]}`, every interest
//! once, first-ranked first).
//! `DELETE /api/interests/{id}` removes one. It's kept out of sight, not
//! deleted, so what kite found for it isn't orphaned.

use axum::extract::{Path, State};
use axum::routing::{get, patch, put};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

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
    if why.is_empty() {
        return Err(ApiError::BadRequest(
            "say why the interest matters to you: scoring reads it".into(),
        ));
    }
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

/// Whether kite has this interest in sight.
fn exists(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.query_row(
        "SELECT 1 FROM interests WHERE id = ?1 AND gone = 0",
        [id],
        |_| Ok(()),
    )
    .optional()?
    .is_some())
}

/// Every interest in sight, first-ranked first. `rank` counts from 1; `on`
/// says whether kite fetches, scores and makes ideas for it.
pub fn list(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    c.prepare(
        "SELECT id, name, why,
                (SELECT json_group_array(term) FROM
                    (SELECT term FROM watch_terms w WHERE w.interest_id = interests.id
                     ORDER BY position)),
                enabled
         FROM interests
         WHERE gone = 0
         ORDER BY rank, name COLLATE NOCASE",
    )?
    .query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "name": r.get::<_, String>(1)?,
            "why": r.get::<_, String>(2)?,
            "watch_terms": serde_json::from_str::<Value>(&r.get::<_, String>(3)?)
                .unwrap_or(json!([])),
            "on": r.get::<_, bool>(4)?,
        }))
    })?
    .collect::<rusqlite::Result<Vec<Value>>>()
    .map(|mut all| {
        for (n, i) in all.iter_mut().enumerate() {
            i["rank"] = json!(n + 1);
        }
        all
    })
}

/// One interest as `GET /api/interests` shows it.
fn one(c: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    Ok(list(c)?.into_iter().find(|i| i["id"] == id))
}

/// Adds an interest, switched on, ranked last. Returns its id.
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
        "INSERT INTO interests (id, name, why, enabled, rank)
         VALUES (?1, ?2, ?3, 1, (SELECT coalesce(max(rank), 0) + 1 FROM interests))",
        params![id, name, why],
    )?;
    Ok(id)
}

#[derive(Deserialize)]
struct New {
    name: String,
    #[serde(default)]
    why: String,
}

#[derive(Deserialize)]
struct Order {
    ids: Vec<String>,
}

/// Ranks the interests in sight in the order given: every one, once.
pub fn rank(c: &mut Connection, ids: &[String]) -> Result<(), ApiError> {
    let mut have: Vec<String> = list(c)?
        .iter()
        .filter_map(|i| i["id"].as_str().map(str::to_owned))
        .collect();
    let mut given = ids.to_vec();
    have.sort();
    given.sort();
    if have != given {
        return Err(ApiError::BadRequest(
            "list every interest once to rank them".into(),
        ));
    }
    let tx = c.transaction()?;
    for (n, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE interests SET rank = ?2 WHERE id = ?1",
            params![id, n as i64 + 1],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Deserialize)]
struct Change {
    on: Option<bool>,
    name: Option<String>,
    why: Option<String>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/interests", get(show).post(add_route))
        .route("/api/interests/order", put(order_route))
        .route(
            "/api/interests/{id}",
            patch(change_route).delete(remove_route),
        )
}

fn missing() -> ApiError {
    ApiError::NotFound("kite has no such interest".into())
}

async fn show(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let body = state
        .db
        .call(|c| Ok(json!({ "interests": list(c)? })))
        .await?;
    Ok(Json(body))
}

async fn order_route(
    State(state): State<AppState>,
    Json(body): Json<Order>,
) -> ApiResult<Json<Value>> {
    let got = state
        .db
        .call(move |c| {
            Ok(match rank(c, &body.ids) {
                Ok(()) => Ok(json!({ "interests": list(c)? })),
                Err(e) => Err(e),
            })
        })
        .await??;
    Ok(Json(got))
}

async fn add_route(State(state): State<AppState>, Json(body): Json<New>) -> ApiResult<Json<Value>> {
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
            if !exists(c, &id)? {
                return Ok(Err(missing()));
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
            if !exists(c, &id)? {
                return Ok(Err(missing()));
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
            c.execute_batch("INSERT INTO interests (id, name) VALUES ('rust', 'Rust')")
                .unwrap();
        })
        .await;
        app
    }

    #[tokio::test]
    async fn adds_changes_and_removes_interests() {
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
        assert_eq!(body["on"], true);
        let id = body["id"].as_str().unwrap().to_owned();

        let (status, body) = app
            .request(
                Method::POST,
                "/api/interests",
                Some(json!({"name": "rust", "why": "again"})),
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
    async fn every_interest_changes_and_goes() {
        let app = app().await;
        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/interests/rust",
                Some(json!({"on": false, "why": "I write it daily"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            (body["on"].clone(), body["why"].clone()),
            (json!(false), json!("I write it daily"))
        );
        let (status, _) = app
            .request(Method::DELETE, "/api/interests/rust", None)
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/interests/nope",
                Some(json!({"on": true})),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_interest_needs_a_why() {
        let app = app().await;
        for body in [
            json!({"name": "Bread"}),
            json!({"name": "Bread", "why": "  "}),
        ] {
            let (status, body) = app
                .request(Method::POST, "/api/interests", Some(body))
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(body["error"]["message"].as_str().unwrap().contains("why"));
        }
        let (status, _) = app
            .request(
                Method::PATCH,
                "/api/interests/rust",
                Some(json!({"why": ""})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn you_rank_your_interests() {
        let app = app().await;
        let mut ids = vec!["rust".to_owned()];
        for name in ["Bread", "Go"] {
            let (_, body) = app
                .request(
                    Method::POST,
                    "/api/interests",
                    Some(json!({"name": name, "why": "it matters"})),
                )
                .await;
            ids.push(body["id"].as_str().unwrap().to_owned());
        }
        let ranked = |body: &serde_json::Value| -> Vec<(String, i64)> {
            body["interests"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    (
                        i["name"].as_str().unwrap().into(),
                        i["rank"].as_i64().unwrap(),
                    )
                })
                .collect()
        };
        let (_, body) = app.request(Method::GET, "/api/interests", None).await;
        assert_eq!(
            ranked(&body),
            [("Rust".into(), 1), ("Bread".into(), 2), ("Go".into(), 3)]
        );

        let order = json!({"ids": [ids[2], ids[0], ids[1]]});
        let (status, body) = app
            .request(Method::PUT, "/api/interests/order", Some(order))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            ranked(&body),
            [("Go".into(), 1), ("Rust".into(), 2), ("Bread".into(), 3)]
        );

        for ids in [
            json!([ids[0], ids[1]]),
            json!([ids[0], ids[0], ids[1], ids[2]]),
        ] {
            let (status, _) = app
                .request(
                    Method::PUT,
                    "/api/interests/order",
                    Some(json!({"ids": ids})),
                )
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }

        let (_, body) = app
            .request(
                Method::POST,
                "/api/interests",
                Some(json!({"name": "Chess", "why": "for fun"})),
            )
            .await;
        assert_eq!(body["rank"], 4, "a new interest goes last");
    }
}
