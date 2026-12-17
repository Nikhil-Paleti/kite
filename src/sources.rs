//! Sources: the places kite reads on a schedule, and the scheduler that
//! reads them. Each source has its own interval (a new one takes
//! `sources.default_minutes`) and backs off after failures, doubling the
//! wait each time up to `sources.max_backoff_minutes`.
//!
//! `GET /api/sources` lists them with how the last read went and the kinds
//! kite can read. `POST /api/sources` adds one, `PATCH /api/sources/{id}`
//! changes one, `DELETE /api/sources/{id}` removes it (its items stay), and
//! `POST /api/sources/{id}/run` reads it now.

use std::time::Duration;

use anyhow::bail;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{ApiError, ApiResult};
use crate::items::{self, Found, Rules};
use crate::{AppState, now_ms, settings};

/// A kind of source kite can read.
pub struct Kind {
    pub kind: &'static str,
    pub about: &'static str,
    /// What its `config` takes, besides `only_matching`, for the app's form.
    pub config: &'static [(&'static str, &'static str)],
}

/// Every kind of source kite can read.
pub const KINDS: &[Kind] = &[
    Kind {
        kind: "rss",
        about: "An RSS or Atom feed: an arXiv listing, a blog, a YouTube channel, GitHub releases.",
        config: &[("url", "The feed's address.")],
    },
    Kind {
        kind: "hf_papers",
        about: "Hugging Face daily papers. A paper also found on arXiv is stored once.",
        config: &[],
    },
    Kind {
        kind: "hn_front",
        about: "The Hacker News front page.",
        config: &[],
    },
    Kind {
        kind: "hn_search",
        about: "Hacker News stories that mention each active interest's watch terms. Tied to an interest, it searches only for that one.",
        config: &[],
    },
    #[cfg(test)]
    Kind {
        kind: "test",
        about: "Returns config.items, or fails with config.fail.",
        config: &[],
    },
    Kind {
        kind: "youtube_search",
        about: "YouTube videos that mention each active interest's watch terms, one search per term, up to youtube.daily_calls a day. Needs youtube.api_key.",
        config: &[],
    },
];

fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.kind == name)
}

/// Checks a source's config for its kind and returns it as stored.
fn check_config(kind: &str, config: Value) -> Result<Value, String> {
    let Value::Object(mut map) = config else {
        return Err("config takes an object".into());
    };
    match map.get("only_matching") {
        None | Some(Value::Bool(_)) => {}
        Some(_) => return Err("config.only_matching takes true or false".into()),
    }
    if kind == "rss" {
        let url = map
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || url::Url::parse(url).is_err()
        {
            return Err("an rss source needs config.url, the feed's http or https address".into());
        }
        let url = url.to_owned();
        map.insert("url".into(), json!(url));
    }
    map.retain(|_, v| !v.is_null());
    Ok(Value::Object(map))
}

/// Reads one source. Each kind gets the configured timeout for its calls.
async fn fetch(state: &AppState, s: &Source, timeout: Duration) -> anyhow::Result<Vec<Found>> {
    let max_text = state
        .db
        .call(|c| Ok(settings::int(c, "items.text_chars")?))
        .await?
        .max(0) as usize;
    match s.kind.as_str() {
        "rss" => {
            let url = s.config["url"].as_str().unwrap_or_default();
            crate::feed::parse(&get_text(state, url, timeout).await?, max_text)
        }
        "hf_papers" => crate::hf::daily(state, timeout).await,
        "hn_front" => crate::hn::front(state, timeout).await,
        "hn_search" => crate::hn::search(state, s.interest_id.as_deref(), timeout).await,
        "youtube_search" => crate::youtube::search(state, s.interest_id.as_deref(), timeout).await,
        #[cfg(test)]
        "test" => test_fetch(&s.config),
        other => bail!("kite can't read {other} sources"),
    }
}

/// GETs `url` and returns its body, or says plainly why not.
pub async fn get_text(state: &AppState, url: &str, timeout: Duration) -> anyhow::Result<String> {
    let res = state
        .http
        .get(url)
        .timeout(timeout)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("couldn't reach {url}: {}", short(&e)))?;
    let status = res.status();
    if !status.is_success() {
        bail!("{url} answered {status}");
    }
    Ok(res.text().await?)
}

/// A reqwest error without the address repeated.
pub(crate) fn short(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "it took too long".into()
    } else if e.is_connect() {
        "couldn't connect".into()
    } else {
        let mut s = e.to_string();
        if let Some(u) = e.url() {
            s = s.replace(&format!(" for url ({u})"), "");
        }
        s
    }
}

#[cfg(test)]
fn test_fetch(config: &Value) -> anyhow::Result<Vec<Found>> {
    if let Some(why) = config["fail"].as_str() {
        bail!("{why}");
    }
    Ok(config["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| Found {
            link: i["link"].as_str().unwrap_or_default().into(),
            title: i["title"].as_str().unwrap_or_default().into(),
            ..Found::default()
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct Source {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub config: Value,
    pub interest_id: Option<String>,
    pub every_minutes: i64,
    pub enabled: bool,
}

const COLUMNS: &str = "id, kind, name, config, interest_id, every_minutes, enabled, next_at,
    fails, last_at, last_ok, last_message";

fn source_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        config: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(json!({})),
        interest_id: r.get(4)?,
        every_minutes: r.get(5)?,
        enabled: r.get(6)?,
    })
}

fn row_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let s = source_of(r)?;
    Ok(json!({
        "id": s.id,
        "kind": s.kind,
        "name": s.name,
        "config": s.config,
        "interest_id": s.interest_id,
        "every_minutes": s.every_minutes,
        "enabled": s.enabled,
        "next_at": r.get::<_, i64>(7)?,
        "fails": r.get::<_, i64>(8)?,
        "last": {
            "at": r.get::<_, Option<i64>>(9)?,
            "ok": r.get::<_, Option<bool>>(10)?,
            "message": r.get::<_, String>(11)?,
        },
    }))
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    c.prepare(&format!("SELECT {COLUMNS} FROM sources ORDER BY name, id"))?
        .query_map([], row_json)?
        .collect()
}

fn one(c: &Connection, id: i64) -> rusqlite::Result<Option<Value>> {
    c.query_row(
        &format!("SELECT {COLUMNS} FROM sources WHERE id = ?1"),
        [id],
        row_json,
    )
    .optional()
}

fn load(c: &Connection, id: i64) -> rusqlite::Result<Option<Source>> {
    c.query_row(
        &format!("SELECT {COLUMNS} FROM sources WHERE id = ?1"),
        [id],
        source_of,
    )
    .optional()
}

/// What a read did, as the source's status line says it.
fn summary(s: &items::Stored) -> String {
    format!(
        "{} new, {} seen before, {} dropped",
        s.new, s.seen, s.dropped
    )
}

/// Reads one source now and records how it went. A failure is recorded
/// and returned; the source then waits longer before its next turn.
pub async fn run(state: &AppState, source: Source) -> anyhow::Result<items::Stored> {
    let timeout = state
        .db
        .call(|c| Ok(settings::int(c, "http.timeout_seconds")?))
        .await?;
    let timeout = Duration::from_secs(timeout.max(1) as u64);
    let result = fetch(state, &source, timeout).await;
    let id = source.id;
    let every = source.every_minutes.max(1);
    let outcome = match result {
        Ok(found) => {
            state
                .db
                .call(move |c| {
                    let rules = Rules::load(c)?;
                    let from = items::From {
                        source_id: Some(source.id),
                        kind: &source.kind,
                        interest: source.interest_id.as_deref(),
                        only_matching: source.config["only_matching"].as_bool().unwrap_or(false),
                    };
                    let now = now_ms();
                    let stored = items::store(c, &from, found, &rules, now)?;
                    c.execute(
                        "UPDATE sources SET fails = 0, last_at = ?2, last_ok = 1,
                             last_message = ?3, next_at = ?4 WHERE id = ?1",
                        params![id, now, summary(&stored), now + every * 60_000],
                    )?;
                    Ok(stored)
                })
                .await
        }
        Err(e) => Err(e),
    };
    if let Err(e) = &outcome {
        let message = format!("{e:#}");
        tracing::warn!(source = id, error = %message, "reading a source failed");
        state
            .db
            .call(move |c| {
                let cap = settings::int(c, "sources.max_backoff_minutes")?.max(1);
                let fails: i64 =
                    c.query_row("SELECT fails + 1 FROM sources WHERE id = ?1", [id], |r| {
                        r.get(0)
                    })?;
                let wait = every
                    .saturating_mul(1 << (fails - 1).clamp(0, 20))
                    .min(cap.max(every));
                let now = now_ms();
                c.execute(
                    "UPDATE sources SET fails = ?2, last_at = ?3, last_ok = 0,
                         last_message = ?4, next_at = ?5 WHERE id = ?1",
                    params![id, fails, now, message, now + wait * 60_000],
                )?;
                Ok(())
            })
            .await?;
    }
    outcome
}

/// Reads every source that's due, then prunes old items. Returns when the
/// next source is due, or `None` when nothing is scheduled.
pub async fn run_due(state: &AppState) -> anyhow::Result<Option<i64>> {
    let now = now_ms();
    let due: Vec<Source> = state
        .db
        .call(move |c| {
            Ok(c.prepare(&format!(
                "SELECT {COLUMNS} FROM sources WHERE enabled = 1 AND next_at <= ?1
                 ORDER BY next_at, id"
            ))?
            .query_map([now], source_of)?
            .collect::<Result<_, _>>()?)
        })
        .await?;
    for source in due {
        let _ = run(state, source).await; // recorded on the source
    }
    state
        .db
        .call(|c| {
            items::prune(c, now_ms())?;
            Ok(c.query_row(
                "SELECT min(next_at) FROM sources WHERE enabled = 1",
                [],
                |r| r.get(0),
            )?)
        })
        .await
}

/// Reads sources as they come due, forever. Changing a source wakes it.
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let next = match run_due(&state).await {
                Ok(next) => next,
                Err(e) => {
                    tracing::error!(error = format!("{e:#}"), "the source scheduler failed");
                    // Try again once a source changes or after the default wait.
                    let minutes = state
                        .db
                        .call(|c| Ok(settings::int(c, "sources.default_minutes")?))
                        .await
                        .unwrap_or(1);
                    Some(now_ms() + minutes.max(1) * 60_000)
                }
            };
            let wake = state.wake.notified();
            match next {
                Some(at) => {
                    let wait = Duration::from_millis((at - now_ms()).max(0) as u64);
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = wake => {}
                    }
                }
                None => wake.await,
            }
        }
    })
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sources", get(show).post(add))
        .route(
            "/api/sources/{id}",
            axum::routing::patch(change).delete(remove),
        )
        .route("/api/sources/{id}/run", post(run_now))
}

async fn show(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let (sources, youtube_calls) = state
        .db
        .call(|c| Ok((list(c)?, crate::youtube::calls_today(c)?)))
        .await?;
    let kinds: Vec<Value> = KINDS
        .iter()
        .map(|k| {
            let config: Map<String, Value> = k
                .config
                .iter()
                .map(|(key, about)| ((*key).to_owned(), json!(about)))
                .collect();
            json!({ "kind": k.kind, "about": k.about, "config": config })
        })
        .collect();
    Ok(Json(json!({
        "sources": sources,
        "kinds": kinds,
        "youtube_calls_today": youtube_calls,
    })))
}

#[derive(Deserialize)]
struct NewSource {
    kind: String,
    name: Option<String>,
    #[serde(default)]
    config: Option<Value>,
    interest_id: Option<String>,
    every_minutes: Option<i64>,
}

fn check_interest(c: &Connection, id: &str) -> anyhow::Result<()> {
    let known = c
        .query_row(
            "SELECT 1 FROM interests WHERE id = ?1 AND gone = 0",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !known {
        return Err(ApiError::BadRequest(format!("kite has no interest {id:?}")).into());
    }
    Ok(())
}

fn check_every(n: i64) -> ApiResult<i64> {
    if (1..=10080).contains(&n) {
        Ok(n)
    } else {
        Err(ApiError::BadRequest(
            "every_minutes takes a whole number from 1 to 10080".into(),
        ))
    }
}

async fn add(State(state): State<AppState>, Json(body): Json<NewSource>) -> ApiResult<Json<Value>> {
    let k = kind(&body.kind).ok_or_else(|| {
        ApiError::BadRequest(format!(
            "kite can't read {:?} sources; it reads {}",
            body.kind,
            KINDS.iter().map(|k| k.kind).collect::<Vec<_>>().join(", ")
        ))
    })?;
    let config =
        check_config(k.kind, body.config.unwrap_or(json!({}))).map_err(ApiError::BadRequest)?;
    let name = body
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| k.kind.to_owned());
    let every = body.every_minutes.map(check_every).transpose()?;
    let added = state
        .db
        .call(move |c| {
            if let Some(i) = &body.interest_id {
                check_interest(c, i)?;
            }
            let every = match every {
                Some(n) => n,
                None => settings::int(c, "sources.default_minutes")?,
            };
            c.execute(
                "INSERT INTO sources (kind, name, config, interest_id, every_minutes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    k.kind,
                    name,
                    config.to_string(),
                    body.interest_id,
                    every,
                    now_ms()
                ],
            )?;
            Ok(one(c, c.last_insert_rowid())?)
        })
        .await?;
    state.wake.notify_one();
    Ok(Json(added.unwrap_or_default()))
}

#[derive(Deserialize)]
struct SourceChange {
    name: Option<String>,
    config: Option<Value>,
    /// `null` unties it from its interest; leave it out to keep it.
    #[serde(default, deserialize_with = "some")]
    interest_id: Option<Option<String>>,
    every_minutes: Option<i64>,
    enabled: Option<bool>,
}

fn some<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

async fn change(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SourceChange>,
) -> ApiResult<Json<Value>> {
    let every = body.every_minutes.map(check_every).transpose()?;
    let changed = state
        .db
        .call(move |c| {
            let Some(s) = load(c, id)? else {
                return Ok(None);
            };
            let config = match body.config {
                Some(v) => check_config(&s.kind, v).map_err(ApiError::BadRequest)?,
                None => s.config,
            };
            let name = match body.name.map(|n| n.trim().to_owned()) {
                Some(n) if n.is_empty() => {
                    return Err(ApiError::BadRequest("a source needs a name".into()).into());
                }
                Some(n) => n,
                None => s.name,
            };
            let interest = match body.interest_id {
                Some(Some(i)) => {
                    check_interest(c, &i)?;
                    Some(i)
                }
                Some(None) => None,
                None => s.interest_id,
            };
            let enabled = body.enabled.unwrap_or(s.enabled);
            // Turning a source back on, or changing how it's read, reads it soon.
            c.execute(
                "UPDATE sources SET name = ?2, config = ?3, interest_id = ?4,
                     every_minutes = ?5, enabled = ?6, next_at = ?7
                 WHERE id = ?1",
                params![
                    id,
                    name,
                    config.to_string(),
                    interest,
                    every.unwrap_or(s.every_minutes),
                    enabled,
                    0
                ],
            )?;
            Ok(one(c, id)?)
        })
        .await?;
    state.wake.notify_one();
    changed
        .map(Json)
        .ok_or_else(|| ApiError::NotFound("no such source".into()))
}

async fn remove(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let n = state
        .db
        .call(move |c| Ok(c.execute("DELETE FROM sources WHERE id = ?1", [id])?))
        .await?;
    if n == 0 {
        return Err(ApiError::NotFound("no such source".into()));
    }
    state.wake.notify_one();
    Ok(Json(json!({ "deleted": id })))
}

/// Reads a source now. A failed read is still a 200; the source's `last`
/// says why.
async fn run_now(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let source = state
        .db
        .call(move |c| Ok(load(c, id)?))
        .await?
        .ok_or_else(|| ApiError::NotFound("no such source".into()))?;
    let _ = run(&state, source).await;
    state.wake.notify_one();
    let row = state.db.call(move |c| Ok(one(c, id)?)).await?;
    Ok(Json(row.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    async fn add_test(app: &TestApp, config: Value) -> Value {
        let (status, body) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "test", "name": "Test feed", "config": config })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    #[tokio::test]
    async fn a_source_is_added_read_and_changed() {
        let app = TestApp::new().await;
        let s = add_test(
            &app,
            json!({ "items": [
                { "link": "https://a.example/1", "title": "One" },
                { "link": "https://a.example/1?utm_source=x", "title": "One again" },
            ]}),
        )
        .await;
        assert_eq!(s["every_minutes"], 60, "the default from settings");
        assert_eq!(s["next_at"], 0, "due now");
        let id = s["id"].as_i64().unwrap();

        let (status, body) = app
            .request(Method::POST, &format!("/api/sources/{id}/run"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["last"]["ok"], true);
        assert_eq!(body["last"]["message"], "1 new, 1 seen before, 0 dropped");
        assert!(body["next_at"].as_i64().unwrap() > now_ms() + 59 * 60_000);

        let (status, body) = app
            .request(
                Method::PATCH,
                &format!("/api/sources/{id}"),
                Some(json!({ "every_minutes": 5, "enabled": false })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            (body["every_minutes"].as_i64(), body["enabled"].as_bool()),
            (Some(5), Some(false))
        );

        let (_, body) = app.get("/api/sources").await;
        assert_eq!(body["sources"].as_array().unwrap().len(), 1);
        assert!(
            body["kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"] == "test")
        );

        let (status, _) = app
            .request(Method::DELETE, &format!("/api/sources/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = app
            .request(Method::DELETE, &format!("/api/sources/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn bad_sources_are_refused() {
        let app = TestApp::new().await;
        for body in [
            json!({ "kind": "gopher" }),
            json!({ "kind": "test", "config": [] }),
            json!({ "kind": "test", "config": { "only_matching": "yes" } }),
            json!({ "kind": "test", "interest_id": "nope" }),
            json!({ "kind": "test", "every_minutes": 0 }),
        ] {
            let (status, got) = app
                .request(Method::POST, "/api/sources", Some(body.clone()))
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {got}");
        }
    }

    #[tokio::test]
    async fn failures_back_off_up_to_the_cap() {
        let app = TestApp::new().await;
        let s = add_test(&app, json!({ "fail": "the site is down" })).await;
        let id = s["id"].as_i64().unwrap();
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "sources.max_backoff_minutes": 150 })),
        )
        .await;
        let mut waits = Vec::new();
        for _ in 0..4 {
            let before = now_ms();
            let (_, body) = app
                .request(Method::POST, &format!("/api/sources/{id}/run"), None)
                .await;
            assert_eq!(body["last"]["ok"], false);
            assert_eq!(body["last"]["message"], "the site is down");
            waits.push((body["next_at"].as_i64().unwrap() - before + 30_000) / 60_000);
        }
        assert_eq!(waits, [60, 120, 150, 150]);
    }

    #[tokio::test]
    async fn an_rss_source_reads_its_feed() {
        let feed = axum::Router::new()
            .route(
                "/feed.xml",
                axum::routing::get(|| async { crate::feed::tests::RSS }),
            )
            .route(
                "/broken",
                axum::routing::get(|| async { (StatusCode::BAD_GATEWAY, "") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, feed).await.unwrap() });

        let app = TestApp::new().await;
        let (status, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "rss", "name": "arXiv cs.LG", "config": { "url": format!("{base}/feed.xml") } })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        let id = s["id"].as_i64().unwrap();
        let (_, body) = app
            .request(Method::POST, &format!("/api/sources/{id}/run"), None)
            .await;
        assert_eq!(body["last"]["message"], "2 new, 0 seen before, 0 dropped");
        let urls: Vec<String> = app
            .state()
            .db
            .call(|c| {
                Ok(c.prepare("SELECT url FROM items ORDER BY url")?
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<_, _>>()?)
            })
            .await
            .unwrap();
        assert_eq!(
            urls,
            [
                "https://arxiv.org/abs/2412.00001",
                "https://blog.example/post-2"
            ]
        );

        app.request(
            Method::PATCH,
            &format!("/api/sources/{id}"),
            Some(json!({ "config": { "url": format!("{base}/broken") } })),
        )
        .await;
        let (_, body) = app
            .request(Method::POST, &format!("/api/sources/{id}/run"), None)
            .await;
        assert_eq!(body["last"]["ok"], false);
        assert!(
            body["last"]["message"].as_str().unwrap().contains("502"),
            "{body}"
        );

        let (status, _) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "rss", "config": { "url": "ftp://x" } })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn the_scheduler_reads_what_is_due() {
        let app = TestApp::new().await;
        add_test(
            &app,
            json!({ "items": [{ "link": "https://a.example/x", "title": "X" }] }),
        )
        .await;
        let state = app.state();
        let next = run_due(&state).await.unwrap().unwrap();
        assert!(next > now_ms());
        let n: i64 = state
            .db
            .call(|c| Ok(c.query_row("SELECT count(*) FROM items", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(n, 1);
        // Nothing else is due, so a second pass reads nothing.
        assert_eq!(run_due(&state).await.unwrap(), Some(next));
    }
}
