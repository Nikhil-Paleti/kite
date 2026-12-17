//! Reading your interests from slate. kite never changes them here; slate
//! is where you do that. kite asks slate's `GET /api/interests` with a
//! read-only agent token from your login service (`Authorization: Bearer`),
//! keeps a copy, and asks again every `slate.sync_minutes`.
//!
//! `GET /api/interests` shows kite's copy and how the last sync went;
//! `POST /api/interests/sync` syncs now.

use std::time::Duration;

use anyhow::{Context, bail};
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::ApiResult;
use crate::{AppState, now_ms, settings};

/// One interest as slate sends it. Fields kite doesn't use are ignored.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Interest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub notes: String,
    pub state: String,
    #[serde(default)]
    pub spaces: Vec<String>,
    #[serde(default)]
    pub position: String,
}

#[derive(Deserialize)]
struct Listing {
    interests: Vec<Interest>,
}

/// Asks slate for every interest.
pub async fn fetch(
    http: &reqwest::Client,
    base: &str,
    token: &str,
    timeout: Duration,
) -> anyhow::Result<Vec<Interest>> {
    let url = format!("{}/api/interests", base.trim_end_matches('/'));
    let res = http
        .get(&url)
        .bearer_auth(token)
        .timeout(timeout)
        .send()
        .await
        .with_context(|| format!("couldn't reach slate at {base}"))?;
    match res.status().as_u16() {
        200 => {}
        401 => bail!("slate didn't accept the token: check slate.token"),
        403 => bail!("slate refused the token: it may be for another app or revoked"),
        404 => bail!("slate has no interests API at {url}: check slate.url"),
        code => bail!("slate answered {code}"),
    }
    let listing: Listing = res
        .json()
        .await
        .context("slate's answer wasn't the interests list kite expects")?;
    Ok(listing.interests)
}

/// What one sync changed.
#[derive(Debug, Default, PartialEq)]
pub struct Counts {
    pub added: usize,
    pub changed: usize,
    pub gone: usize,
}

/// Replaces kite's copy with `interests`. One that slate no longer lists
/// is marked gone, not deleted, and comes back if slate lists it again.
/// Interests added in kite are left alone, and so is each one's switch: a
/// new interest starts switched on when slate has it active.
pub fn store(c: &mut Connection, interests: &[Interest], now: i64) -> anyhow::Result<Counts> {
    let tx = c.transaction()?;
    let mut counts = Counts::default();
    for i in interests {
        let spaces = serde_json::to_string(&i.spaces)?;
        let before: Option<(String, String, String, String, String, String, i64)> = tx
            .query_row(
                "SELECT name, why, notes, state, spaces, position, gone
                 FROM interests WHERE id = ?1",
                [&i.id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let now_row = (
            i.name.clone(),
            i.why.clone(),
            i.notes.clone(),
            i.state.clone(),
            spaces.clone(),
            i.position.clone(),
            0,
        );
        match before {
            None => counts.added += 1,
            Some(b) if b != now_row => counts.changed += 1,
            Some(_) => {}
        }
        tx.execute(
            "INSERT INTO interests
                 (id, name, why, notes, state, spaces, position, gone, synced_at, origin, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, 'slate', ?5 = 'active')
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, why = excluded.why,
                 notes = excluded.notes, state = excluded.state, spaces = excluded.spaces,
                 position = excluded.position, gone = 0, synced_at = excluded.synced_at
             WHERE origin = 'slate'",
            params![
                i.id, i.name, i.why, i.notes, i.state, spaces, i.position, now
            ],
        )?;
    }
    let ids = serde_json::to_string(&interests.iter().map(|i| &i.id).collect::<Vec<_>>())?;
    counts.gone = tx.execute(
        "UPDATE interests SET gone = 1
         WHERE gone = 0 AND origin = 'slate' AND id NOT IN (SELECT value FROM json_each(?1))",
        [ids],
    )?;
    tx.commit()?;
    Ok(counts)
}

fn record(c: &Connection, ok: bool, message: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO slate_sync (id, at, ok, message) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET at = excluded.at, ok = excluded.ok,
             message = excluded.message",
        params![now_ms(), ok, message],
    )?;
    Ok(())
}

/// Syncs once, if slate is set up, and records how it went. `Ok(None)`
/// means `slate.url` is empty, so there was nothing to do.
pub async fn sync_once(state: &AppState) -> anyhow::Result<Option<Counts>> {
    let (url, token, timeout) = state
        .db
        .call(|c| {
            Ok((
                settings::text(c, "slate.url")?,
                settings::text(c, "slate.token")?,
                settings::int(c, "http.timeout_seconds")?,
            ))
        })
        .await?;
    if url.is_empty() {
        return Ok(None);
    }
    let timeout = Duration::from_secs(timeout.max(1) as u64);
    let result = if token.is_empty() {
        Err(anyhow::anyhow!(
            "set slate.token to a read-only token for slate"
        ))
    } else {
        fetch(&state.http, &url, &token, timeout).await
    };
    match result {
        Ok(interests) => {
            let counts = state
                .db
                .call(move |c| {
                    let counts = store(c, &interests, now_ms())?;
                    record(
                        c,
                        true,
                        &format!(
                            "{} interests: {} new, {} changed, {} gone",
                            interests.len(),
                            counts.added,
                            counts.changed,
                            counts.gone
                        ),
                    )?;
                    Ok(counts)
                })
                .await?;
            Ok(Some(counts))
        }
        Err(e) => {
            let message = format!("{e:#}");
            tracing::warn!(error = %message, "slate sync failed");
            let m = message.clone();
            state.db.call(move |c| Ok(record(c, false, &m)?)).await?;
            Err(e)
        }
    }
}

/// Syncs now and then every `slate.sync_minutes`, read afresh each time so
/// a change takes effect after the current wait.
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match sync_once(&state).await {
                Ok(Some(counts)) => tracing::info!(?counts, "synced interests from slate"),
                Ok(None) => tracing::debug!("slate.url is empty; not reading slate"),
                Err(_) => {} // logged and recorded by sync_once
            }
            let minutes = state
                .db
                .call(|c| Ok(settings::int(c, "slate.sync_minutes")?))
                .await
                .unwrap_or(1)
                .max(1);
            tokio::time::sleep(Duration::from_secs(minutes as u64 * 60)).await;
        }
    })
}

/// Every interest kite knows, gone ones left out: slate's in slate's order,
/// active first, then the ones added in kite by name. `on` says whether
/// kite fetches, scores and makes ideas for it.
pub fn list(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    c.prepare(
        "SELECT id, name, why, notes, state, spaces, synced_at,
                (SELECT json_group_array(term) FROM
                    (SELECT term FROM watch_terms w WHERE w.interest_id = interests.id
                     ORDER BY position)),
                origin, enabled
         FROM interests
         WHERE gone = 0
         ORDER BY origin = 'kite',
                  CASE state WHEN 'active' THEN 0 WHEN 'someday' THEN 1 ELSE 2 END,
                  position, name COLLATE NOCASE",
    )?
    .query_map([], |r| {
        let spaces: String = r.get(5)?;
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "name": r.get::<_, String>(1)?,
            "why": r.get::<_, String>(2)?,
            "notes": r.get::<_, String>(3)?,
            "state": r.get::<_, String>(4)?,
            "spaces": serde_json::from_str::<Value>(&spaces).unwrap_or(json!([])),
            "synced_at": r.get::<_, i64>(6)?,
            "watch_terms": serde_json::from_str::<Value>(&r.get::<_, String>(7)?)
                .unwrap_or(json!([])),
            "from": r.get::<_, String>(8)?,
            "on": r.get::<_, bool>(9)?,
        }))
    })?
    .collect()
}

fn last_sync(c: &Connection) -> rusqlite::Result<Value> {
    Ok(c.query_row(
        "SELECT at, ok, message FROM slate_sync WHERE id = 1",
        [],
        |r| {
            Ok(json!({
                "at": r.get::<_, i64>(0)?,
                "ok": r.get::<_, bool>(1)?,
                "message": r.get::<_, String>(2)?,
            }))
        },
    )
    .optional()?
    .unwrap_or(Value::Null))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/interests",
            get(show).post(crate::interests::add_route),
        )
        .route("/api/interests/sync", post(sync_now))
}

async fn show(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let body = state
        .db
        .call(|c| Ok(json!({ "interests": list(c)?, "sync": last_sync(c)? })))
        .await?;
    Ok(Json(body))
}

/// Syncs now. A failed sync is still a 200: the answer's `sync` says why,
/// as it will on the next look.
async fn sync_now(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    if let Ok(None) = sync_once(&state).await {
        return Err(crate::error::ApiError::BadRequest(
            "set slate.url first: kite doesn't read slate without it".into(),
        ));
    }
    show(State(state)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{HeaderMap, Method, StatusCode};
    use axum::response::IntoResponse;

    fn interest(id: &str, name: &str, state: &str) -> Interest {
        Interest {
            id: id.into(),
            name: name.into(),
            why: String::new(),
            notes: String::new(),
            state: state.into(),
            spaces: vec!["PER".into()],
            position: String::new(),
        }
    }

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../migrations/001_settings.sql"))
            .unwrap();
        c.execute_batch(include_str!("../migrations/002_interests.sql"))
            .unwrap();
        c.execute_batch(include_str!("../migrations/003_watch_terms.sql"))
            .unwrap();
        c.execute_batch(include_str!("../migrations/009_interest_toggles.sql"))
            .unwrap();
        c
    }

    #[test]
    fn store_adds_changes_and_marks_gone() {
        let mut c = conn();
        let a = interest("a", "Rust", "active");
        let b = interest("b", "Cooking", "someday");
        assert_eq!(
            store(&mut c, &[a.clone(), b.clone()], 1).unwrap(),
            Counts {
                added: 2,
                changed: 0,
                gone: 0
            }
        );
        assert_eq!(
            store(&mut c, &[a.clone(), b.clone()], 2).unwrap(),
            Counts::default(),
            "nothing changed"
        );
        let mut a2 = a.clone();
        a2.why = "systems work".into();
        assert_eq!(
            store(&mut c, &[a2.clone()], 3).unwrap(),
            Counts {
                added: 0,
                changed: 1,
                gone: 1
            }
        );
        let names: Vec<String> = list(&c)
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["Rust"]);
        // Back again: it was kept, so it counts as changed, not new.
        assert_eq!(
            store(&mut c, &[a2, b], 4).unwrap(),
            Counts {
                added: 0,
                changed: 1,
                gone: 0
            }
        );
        assert_eq!(list(&c).unwrap().len(), 2);
    }

    #[test]
    fn a_sync_keeps_switches_and_kite_interests() {
        let mut c = conn();
        let a = interest("a", "Rust", "active");
        let b = interest("b", "Cooking", "someday");
        store(&mut c, &[a.clone(), b.clone()], 1).unwrap();
        let on = |c: &Connection| -> Vec<(String, bool, String)> {
            list(c)
                .unwrap()
                .iter()
                .map(|i| {
                    (
                        i["name"].as_str().unwrap().to_owned(),
                        i["on"].as_bool().unwrap(),
                        i["from"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        };
        let row = |n: &str, o: bool, f: &str| (n.to_owned(), o, f.to_owned());
        assert_eq!(
            on(&c),
            [row("Rust", true, "slate"), row("Cooking", false, "slate")],
            "active starts on, someday off"
        );
        c.execute_batch(
            "UPDATE interests SET enabled = 0 WHERE id = 'a';
             UPDATE interests SET enabled = 1 WHERE id = 'b';
             INSERT INTO interests (id, name, state, synced_at, origin) VALUES ('kite-1', 'Bread', 'active', 0, 'kite');",
        )
        .unwrap();
        let counts = store(&mut c, &[a, b], 2).unwrap();
        assert_eq!(counts.gone, 0, "a sync never removes kite's own");
        assert_eq!(
            on(&c),
            [
                row("Rust", false, "slate"),
                row("Cooking", true, "slate"),
                row("Bread", true, "kite")
            ]
        );
    }

    #[test]
    fn active_interests_come_first() {
        let mut c = conn();
        store(
            &mut c,
            &[
                interest("z", "Old", "archived"),
                interest("s", "Later", "someday"),
                interest("a", "Now", "active"),
            ],
            1,
        )
        .unwrap();
        let states: Vec<String> = list(&c)
            .unwrap()
            .iter()
            .map(|i| i["state"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(states, ["active", "someday", "archived"]);
    }

    /// A stand-in for slate that answers `/api/interests` to one token.
    async fn fake_slate(token: &'static str) -> String {
        let app = Router::new().route(
            "/api/interests",
            get(move |h: HeaderMap| async move {
                let sent = h.get("authorization").and_then(|v| v.to_str().ok());
                if sent != Some(&format!("Bearer {token}")) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({}))).into_response();
                }
                Json(json!({"interests": [
                    {"id": "i1", "name": "Rust", "why": "work", "notes": "", "state": "active",
                     "spaces": ["WRK"], "position": "a", "budget": null, "open_tasks": 3},
                    {"id": "i2", "name": "Cooking", "state": "someday"}
                ]}))
                .into_response()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    async fn set(app: &TestApp, body: Value) {
        let (status, body) = app
            .request(Method::PATCH, "/api/settings", Some(body))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[tokio::test]
    async fn syncs_from_slate_with_the_token() {
        let app = TestApp::new().await;
        let (status, body) = app.request(Method::POST, "/api/interests/sync", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "no slate.url yet: {body}");

        let url = fake_slate("tok-good").await;
        set(&app, json!({"slate.url": url, "slate.token": "tok-good"})).await;
        let (status, body) = app.request(Method::POST, "/api/interests/sync", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["sync"]["ok"], true, "{body}");
        let interests = body["interests"].as_array().unwrap();
        assert_eq!(interests.len(), 2);
        assert_eq!(interests[0]["name"], "Rust");
        assert_eq!(interests[0]["spaces"], json!(["WRK"]));
        assert_eq!(interests[1]["why"], "", "missing fields default");

        let (_, body) = app.get("/api/interests").await;
        assert_eq!(body["interests"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_failed_sync_says_why_and_keeps_the_copy() {
        let app = TestApp::new().await;
        let url = fake_slate("tok-good").await;
        set(&app, json!({"slate.url": url, "slate.token": "tok-good"})).await;
        app.request(Method::POST, "/api/interests/sync", None).await;

        set(&app, json!({"slate.token": "tok-wrong"})).await;
        let (status, body) = app.request(Method::POST, "/api/interests/sync", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["sync"]["ok"], false);
        assert!(
            body["sync"]["message"]
                .as_str()
                .unwrap()
                .contains("didn't accept the token"),
            "{body}"
        );
        assert!(
            !body.to_string().contains("tok-wrong"),
            "the token isn't shown"
        );
        assert_eq!(body["interests"].as_array().unwrap().len(), 2, "copy kept");

        set(&app, json!({"slate.token": ""})).await;
        let (_, body) = app.request(Method::POST, "/api/interests/sync", None).await;
        assert!(
            body["sync"]["message"]
                .as_str()
                .unwrap()
                .contains("set slate.token")
        );
    }
}
