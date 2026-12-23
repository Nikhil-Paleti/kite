//! Sources: the places kite reads on a schedule, and the scheduler that
//! reads them. Each source has its own interval (a new one takes
//! `sources.default_minutes`) and backs off after failures, doubling the
//! wait each time up to `sources.max_backoff_minutes`. Each feeds a set of
//! interests: every interest that's on (the default), or the ones you pick.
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
    /// What its `config` takes, for the app's form.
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
        kind: "agent",
        about: "Items an agent you run adds over kite's MCP server with add_items: one that watches GitHub repos, a lab's research pages, anything. Its schedule is how often the agent should deliver; kite shows it as late when it doesn't.",
        config: &[],
    },
    Kind {
        kind: "bluesky",
        about: "Bluesky posts from people, lists and feeds you follow, through Bluesky's public API (no account needed). A post that links somewhere is kept as that link.",
        config: &[(
            "follows",
            "Who to follow, one per line: a handle like @alice.bsky.social, or a bsky.app address for a person, a list or a feed.",
        )],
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
        about: "Hacker News stories from the last hn.search_days that match your searches.",
        config: &[("queries", "What to search for, one search per line.")],
    },
    Kind {
        kind: "shared",
        about: "Links you share with kite: from Add link, your phone's share sheet, the bookmarklet or a shortcut. kite makes this source the first time you share a link.",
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
        about: "Recent YouTube videos that match your searches, one call per search, up to youtube.daily_calls a day. Needs youtube.api_key.",
        config: &[("queries", "What to search for, one search per line.")],
    },
];

/// Whether kite pulls this kind on a schedule. An agent delivers its own
/// items, and Shared takes what you share.
pub fn pulled(kind: &str) -> bool {
    !matches!(kind, "agent" | crate::shared::KIND)
}

/// Why kite doesn't pull a kind it doesn't pull.
fn not_pulled(kind: &str) -> &'static str {
    if kind == crate::shared::KIND {
        "Shared takes the links you share; kite doesn't pull it"
    } else {
        "an agent adds this source's items over MCP; kite doesn't pull it"
    }
}

fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.kind == name)
}

/// Checks a source's config for its kind and returns it as stored.
fn check_config(kind: &str, config: Value) -> Result<Value, String> {
    let Value::Object(mut map) = config else {
        return Err("config takes an object".into());
    };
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
    if kind == "bluesky" {
        let follows = crate::bluesky::follows_of(map.get("follows").unwrap_or(&Value::Null))?;
        map.insert("follows".into(), json!(follows));
    }
    if kind == "hn_search" || kind == "youtube_search" {
        let queries = queries_of(map.get("queries").unwrap_or(&Value::Null))?;
        map.insert("queries".into(), json!(queries));
    }
    map.retain(|_, v| !v.is_null());
    Ok(Value::Object(map))
}

/// A search source's searches: a list of words, or text with one search per
/// line. Blank ones are dropped and repeats kept once.
fn queries_of(v: &Value) -> Result<Vec<String>, String> {
    let raw: Vec<String> = match v {
        Value::Null => Vec::new(),
        Value::String(s) => s.lines().map(str::to_owned).collect(),
        Value::Array(a) => a
            .iter()
            .map(|q| q.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or("config.queries takes a list of words to search for")?,
        _ => return Err("config.queries takes a list of words to search for".into()),
    };
    let mut out: Vec<String> = Vec::new();
    for q in raw {
        let q = q.trim().to_owned();
        if !q.is_empty() && !out.contains(&q) {
            out.push(q);
        }
    }
    Ok(out)
}

/// A source's searches, as stored.
fn queries(s: &Source) -> Vec<String> {
    queries_of(&s.config["queries"]).unwrap_or_default()
}

/// Reads one source, asking only for what changed since `s.cursor` where
/// the place allows it. Each kind gets the configured timeout for its calls.
async fn fetch(state: &AppState, s: &Source, timeout: Duration) -> anyhow::Result<Fetched> {
    let max_text = state
        .db
        .call(|c| Ok(settings::int(c, "items.text_chars")?))
        .await?
        .max(0) as usize;
    match s.kind.as_str() {
        "rss" => {
            let url = s.config["url"].as_str().unwrap_or_default();
            match get_changed(state, url, timeout, &s.cursor).await? {
                Some((body, cursor)) => {
                    Ok(Fetched::new(crate::feed::parse(&body, max_text)?, cursor))
                }
                None => Ok(unchanged(s)),
            }
        }
        "bluesky" => {
            let follows = crate::bluesky::follows_of(&s.config["follows"]).unwrap_or_default();
            let (found, cursor) = crate::bluesky::read(state, &follows, timeout, &s.cursor).await?;
            Ok(Fetched::new(found, cursor))
        }
        "hf_papers" => match crate::hf::daily(state, timeout, &s.cursor).await? {
            Some((found, cursor)) => Ok(Fetched::new(found, cursor)),
            None => Ok(unchanged(s)),
        },
        "hn_front" => Ok(Fetched::new(
            crate::hn::front(state, timeout).await?,
            s.cursor.clone(),
        )),
        "hn_search" => {
            let (found, cursor) = crate::hn::search(state, &queries(s), timeout, &s.cursor).await?;
            Ok(Fetched::new(found, cursor))
        }
        "youtube_search" => {
            let (found, cursor) =
                crate::youtube::search(state, &queries(s), timeout, &s.cursor).await?;
            Ok(Fetched::new(found, cursor))
        }
        "agent" | "shared" => bail!("{}", not_pulled(&s.kind)),
        #[cfg(test)]
        "test" => Ok(Fetched::new(test_fetch(&s.config)?, s.cursor.clone())),
        other => bail!("kite can't read {other} sources"),
    }
}

fn unchanged(s: &Source) -> Fetched {
    Fetched {
        found: Vec::new(),
        cursor: s.cursor.clone(),
        unchanged: true,
    }
}

/// GETs `url` unless it hasn't changed since the ETag or Last-Modified in
/// `cursor`: `None` then. Returns the body and what to send next time.
pub async fn get_changed(
    state: &AppState,
    url: &str,
    timeout: Duration,
    cursor: &Value,
) -> anyhow::Result<Option<(String, Value)>> {
    let mut ask = crate::fetch::Ask::load(state, url).await?.timeout(timeout);
    ask.if_none_match = cursor["etag"].as_str().map(str::to_owned);
    ask.if_modified_since = cursor["last_modified"].as_str().map(str::to_owned);
    let res = crate::fetch::get_ok(state, ask, url).await?;
    if res.status == 304 {
        return Ok(None);
    }
    let mut next = Map::new();
    if let Some(etag) = res.etag {
        next.insert("etag".into(), json!(etag));
    }
    if let Some(at) = res.last_modified {
        next.insert("last_modified".into(), json!(at));
    }
    Ok(Some((res.body, Value::Object(next))))
}

/// GETs `url` and returns its body, or says plainly why not.
pub async fn get_text(state: &AppState, url: &str, timeout: Duration) -> anyhow::Result<String> {
    let ask = crate::fetch::Ask::load(state, url).await?.timeout(timeout);
    let res = crate::fetch::get_ok(state, ask, url).await?;
    if res.status == 304 {
        bail!("{url} answered 304 Not Modified to a plain GET");
    }
    Ok(res.body)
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
    /// Feeds every interest that's on, rather than only `interests`.
    pub all_interests: bool,
    pub every_minutes: i64,
    pub enabled: bool,
    /// What it remembers between pulls; see [`fetch`].
    pub cursor: Value,
}

const COLUMNS: &str = "id, kind, name, config, all_interests, every_minutes, enabled, next_at,
    fails, last_at, last_ok, last_message, cursor";

/// The interests a source picked, by rank. Empty when it feeds them all.
fn picked(c: &Connection, id: i64) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached(
        "SELECT n.id FROM source_interests s JOIN interests n ON n.id = s.interest_id
         WHERE s.source_id = ?1 AND n.gone = 0 ORDER BY n.rank, n.name",
    )?
    .query_map([id], |r| r.get(0))?
    .collect()
}

/// The interests that are on that a source feeds now: what it files items
/// under.
pub fn feeds(c: &Connection, s: &Source) -> rusqlite::Result<Vec<String>> {
    let sql = if s.all_interests {
        "SELECT id FROM interests WHERE gone = 0 AND enabled = 1 AND ?1 = ?1 ORDER BY rank, name"
    } else {
        "SELECT n.id FROM source_interests s JOIN interests n ON n.id = s.interest_id
         WHERE s.source_id = ?1 AND n.gone = 0 AND n.enabled = 1 ORDER BY n.rank, n.name"
    };
    c.prepare_cached(sql)?
        .query_map([s.id], |r| r.get(0))?
        .collect()
}

fn source_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: r.get(0)?,
        kind: r.get(1)?,
        name: r.get(2)?,
        config: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(json!({})),
        all_interests: r.get(4)?,
        every_minutes: r.get(5)?,
        enabled: r.get(6)?,
        cursor: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or(json!({})),
    })
}

fn row_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let s = source_of(r)?;
    Ok(json!({
        "id": s.id,
        "kind": s.kind,
        "name": s.name,
        "config": s.config,
        "all_interests": s.all_interests,
        "interests": [],
        "every_minutes": s.every_minutes,
        "enabled": s.enabled,
        "next_at": r.get::<_, i64>(7)?,
        "fails": r.get::<_, i64>(8)?,
        "last": {
            "at": r.get::<_, Option<i64>>(9)?,
            "ok": r.get::<_, Option<bool>>(10)?,
            "message": r.get::<_, String>(11)?,
        },
        "late": late(&s, r.get(9)?, now_ms()),
    }))
}

/// Whether an agent's source missed its delivery: nothing in twice its
/// schedule since the last one. One that never delivered isn't late yet.
fn late(s: &Source, last_at: Option<i64>, now: i64) -> bool {
    s.kind == "agent"
        && s.enabled
        && last_at.is_some_and(|at| now > at + 2 * s.every_minutes.max(1) * 60_000)
}

/// Stores what an agent delivered for one of its sources and records it
/// as the source's last pull. Only an agent's source that's on takes items.
pub fn deliver(c: &mut Connection, id: i64, found: Vec<Found>, now: i64) -> anyhow::Result<Value> {
    let Some(source) = load(c, id)? else {
        bail!("kite has no source {id}");
    };
    if source.kind != "agent" {
        bail!(
            "source {id} is a {} source, which kite reads itself; add items to an agent source",
            source.kind
        );
    }
    if !source.enabled {
        bail!("source {id} is switched off");
    }
    let max_text = settings::int(c, "items.text_chars")?.max(0) as usize;
    let found: Vec<Found> = found
        .into_iter()
        .map(|mut f| {
            f.text = crate::feed::clip(&f.text, max_text);
            f
        })
        .collect();
    let rules = Rules::load(c)?;
    let interests = feeds(c, &source)?;
    let from = items::From {
        source_id: Some(id),
        kind: "agent",
        interests: &interests,
    };
    let stored = items::store(c, &from, found, &rules, now)?;
    c.execute(
        "UPDATE sources SET fails = 0, last_at = ?2, last_ok = 1, last_message = ?3,
             next_at = ?4 WHERE id = ?1",
        params![
            id,
            now,
            summary(&stored),
            now + source.every_minutes.max(1) * 60_000
        ],
    )?;
    Ok(json!({ "new": stored.new, "seen": stored.seen, "dropped": stored.dropped }))
}

/// Adds the interests a source picked to its row.
fn with_picked(c: &Connection, mut row: Value) -> rusqlite::Result<Value> {
    if let Some(id) = row["id"].as_i64() {
        row["interests"] = json!(picked(c, id)?);
    }
    Ok(row)
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    let rows: Vec<Value> = c
        .prepare(&format!("SELECT {COLUMNS} FROM sources ORDER BY name, id"))?
        .query_map([], row_json)?
        .collect::<Result<_, _>>()?;
    rows.into_iter().map(|r| with_picked(c, r)).collect()
}

fn one(c: &Connection, id: i64) -> rusqlite::Result<Option<Value>> {
    c.query_row(
        &format!("SELECT {COLUMNS} FROM sources WHERE id = ?1"),
        [id],
        row_json,
    )
    .optional()?
    .map(|r| with_picked(c, r))
    .transpose()
}

pub(crate) fn load(c: &Connection, id: i64) -> rusqlite::Result<Option<Source>> {
    c.query_row(
        &format!("SELECT {COLUMNS} FROM sources WHERE id = ?1"),
        [id],
        source_of,
    )
    .optional()
}

/// What a read did, as the source's status line says it.
fn summary(s: &items::Stored) -> String {
    let mut line = format!("{} new, {} already seen", s.new, s.seen);
    if s.dropped > 0 {
        line.push_str(&format!(", {} filtered out", s.dropped));
    }
    line
}

/// What one pull brought back, and what the source remembers for the next.
pub struct Fetched {
    pub found: Vec<Found>,
    pub cursor: Value,
    /// The place said nothing changed since the last pull.
    pub unchanged: bool,
}

impl Fetched {
    fn new(found: Vec<Found>, cursor: Value) -> Self {
        Self {
            found,
            cursor,
            unchanged: false,
        }
    }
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
        Ok(fetched) => {
            state
                .db
                .call(move |c| {
                    let rules = Rules::load(c)?;
                    let interests = feeds(c, &source)?;
                    let from = items::From {
                        source_id: Some(source.id),
                        kind: &source.kind,
                        interests: &interests,
                    };
                    let now = now_ms();
                    let stored = items::store(c, &from, fetched.found, &rules, now)?;
                    let message = if fetched.unchanged {
                        "no change since the last pull".to_owned()
                    } else {
                        summary(&stored)
                    };
                    c.execute(
                        "UPDATE sources SET fails = 0, last_at = ?2, last_ok = 1,
                             last_message = ?3, next_at = ?4, cursor = ?5 WHERE id = ?1",
                        params![
                            id,
                            now,
                            message,
                            now + every * 60_000,
                            fetched.cursor.to_string()
                        ],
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
                "SELECT {COLUMNS} FROM sources
                 WHERE enabled = 1 AND kind NOT IN ('agent', 'shared') AND next_at <= ?1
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
                "SELECT min(next_at) FROM sources
                 WHERE enabled = 1 AND kind NOT IN ('agent', 'shared')",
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

/// The kinds of source kite reads, each with what it is and what its
/// `config` takes.
pub fn kinds() -> Vec<Value> {
    KINDS
        .iter()
        .map(|k| {
            let config: Map<String, Value> = k
                .config
                .iter()
                .map(|(key, about)| ((*key).to_owned(), json!(about)))
                .collect();
            json!({ "kind": k.kind, "about": k.about, "config": config })
        })
        .collect()
}

async fn show(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let (sources, youtube_calls) = state
        .db
        .call(|c| Ok((list(c)?, crate::youtube::calls_today(c)?)))
        .await?;
    let kinds = kinds();
    Ok(Json(json!({
        "sources": sources,
        "kinds": kinds,
        "youtube_calls_today": youtube_calls,
    })))
}

/// A source to add, as `POST /api/sources` and MCP's add_source take it.
#[derive(Deserialize)]
pub struct NewSource {
    kind: String,
    name: Option<String>,
    #[serde(default)]
    config: Option<Value>,
    /// Feed every interest that's on. Leave it out to feed them all unless
    /// `interests` picks some.
    all_interests: Option<bool>,
    /// The interests it feeds when it doesn't feed them all.
    interests: Option<Vec<String>>,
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

/// Sets the interests a source picked, checking each.
fn pick(c: &Connection, source: i64, interests: &[String]) -> anyhow::Result<()> {
    for i in interests {
        check_interest(c, i)?;
    }
    c.execute(
        "DELETE FROM source_interests WHERE source_id = ?1",
        [source],
    )?;
    for i in interests {
        c.execute(
            "INSERT OR IGNORE INTO source_interests (source_id, interest_id) VALUES (?1, ?2)",
            params![source, i],
        )?;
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
    Ok(Json(add_source(&state, body).await?))
}

/// Adds a source, which kite reads soon. Returns it as the list shows it.
pub async fn add_source(state: &AppState, body: NewSource) -> ApiResult<Value> {
    let k = kind(&body.kind).ok_or_else(|| {
        ApiError::BadRequest(format!(
            "kite can't read {:?} sources; it reads {}",
            body.kind,
            KINDS.iter().map(|k| k.kind).collect::<Vec<_>>().join(", ")
        ))
    })?;
    if k.kind == crate::shared::KIND {
        return Err(ApiError::BadRequest(
            "kite makes the Shared source itself the first time you share a link".into(),
        ));
    }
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
            let every = match every {
                Some(n) => n,
                None => settings::int(c, "sources.default_minutes")?,
            };
            let picked = body.interests.unwrap_or_default();
            let all = body.all_interests.unwrap_or(picked.is_empty());
            let tx = c.transaction()?;
            tx.execute(
                "INSERT INTO sources (kind, name, config, all_interests, every_minutes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![k.kind, name, config.to_string(), all, every, now_ms()],
            )?;
            let id = tx.last_insert_rowid();
            pick(&tx, id, &picked)?;
            tx.commit()?;
            Ok(one(c, id)?)
        })
        .await?;
    state.wake.notify_one();
    Ok(added.unwrap_or_default())
}

/// A change to a source, as `PATCH /api/sources/{id}` and MCP's
/// change_source take it: whatever is left out stays.
#[derive(Deserialize)]
pub struct SourceChange {
    name: Option<String>,
    config: Option<Value>,
    all_interests: Option<bool>,
    interests: Option<Vec<String>>,
    every_minutes: Option<i64>,
    enabled: Option<bool>,
}

async fn change(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<SourceChange>,
) -> ApiResult<Json<Value>> {
    Ok(Json(change_source(&state, id, body).await?))
}

/// Changes a source. Turning it back on, or changing how it's read, reads
/// it soon.
pub async fn change_source(state: &AppState, id: i64, body: SourceChange) -> ApiResult<Value> {
    let every = body.every_minutes.map(check_every).transpose()?;
    let changed = state
        .db
        .call(move |c| {
            let Some(s) = load(c, id)? else {
                return Ok(None);
            };
            let config = match body.config {
                Some(v) => check_config(&s.kind, v).map_err(ApiError::BadRequest)?,
                None => s.config.clone(),
            };
            // Reading it differently starts over: no remembered ETag or times.
            let cursor = if config == s.config {
                s.cursor.to_string()
            } else {
                "{}".to_owned()
            };
            let name = match body.name.map(|n| n.trim().to_owned()) {
                Some(n) if n.is_empty() => {
                    return Err(ApiError::BadRequest("a source needs a name".into()).into());
                }
                Some(n) => n,
                None => s.name,
            };
            let all = body.all_interests.unwrap_or(s.all_interests);
            let enabled = body.enabled.unwrap_or(s.enabled);
            let tx = c.transaction()?;
            if let Some(picked) = &body.interests {
                pick(&tx, id, picked)?;
            }
            // Turning a source back on, or changing how it's read, reads it soon.
            tx.execute(
                "UPDATE sources SET name = ?2, config = ?3, all_interests = ?4,
                     every_minutes = ?5, enabled = ?6, next_at = ?7, cursor = ?8
                 WHERE id = ?1",
                params![
                    id,
                    name,
                    config.to_string(),
                    all,
                    every.unwrap_or(s.every_minutes),
                    enabled,
                    0,
                    cursor
                ],
            )?;
            tx.commit()?;
            Ok(one(c, id)?)
        })
        .await?;
    state.wake.notify_one();
    changed.ok_or_else(|| ApiError::NotFound("no such source".into()))
}

async fn remove(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    Ok(Json(remove_source(&state, id).await?))
}

/// Removes a source. The items it found stay.
pub async fn remove_source(state: &AppState, id: i64) -> ApiResult<Value> {
    let n = state
        .db
        .call(move |c| Ok(c.execute("DELETE FROM sources WHERE id = ?1", [id])?))
        .await?;
    if n == 0 {
        return Err(ApiError::NotFound("no such source".into()));
    }
    state.wake.notify_one();
    Ok(json!({ "deleted": id }))
}

/// Reads a source now. A failed read is still a 200; the source's `last`
/// says why.
async fn run_now(State(state): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    Ok(Json(run_source(&state, id).await?))
}

/// Reads a source now and returns it, with how the read went in `last`.
pub async fn run_source(state: &AppState, id: i64) -> ApiResult<Value> {
    let source = state
        .db
        .call(move |c| Ok(load(c, id)?))
        .await?
        .ok_or_else(|| ApiError::NotFound("no such source".into()))?;
    if !pulled(&source.kind) {
        return Err(ApiError::BadRequest(not_pulled(&source.kind).into()));
    }
    let _ = run(state, source).await;
    state.wake.notify_one();
    let row = state.db.call(move |c| Ok(one(c, id)?)).await?;
    Ok(row.unwrap_or_default())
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
        assert_eq!(body["last"]["message"], "1 new, 1 already seen");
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
            json!({ "kind": "test", "interests": ["nope"] }),
            json!({ "kind": "test", "every_minutes": 0 }),
        ] {
            let (status, got) = app
                .request(Method::POST, "/api/sources", Some(body.clone()))
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body} -> {got}");
        }
    }

    #[tokio::test]
    async fn a_source_feeds_every_interest_or_the_ones_it_picks() {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, rank) VALUES
                    ('rust', 'Rust', 1), ('gpu', 'GPU kernels', 2), ('off', 'Off', 3);
                 UPDATE interests SET enabled = 0 WHERE id = 'off';",
            )
            .unwrap();
        })
        .await;
        let (status, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "test", "interests": ["gpu", "off"],
                             "config": { "items": [{ "link": "https://a.example/1", "title": "One" }] } })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        assert_eq!(s["all_interests"], false);
        assert_eq!(s["interests"], json!(["gpu", "off"]));
        let id = s["id"].as_i64().unwrap();
        app.request(Method::POST, &format!("/api/sources/{id}/run"), None)
            .await;
        let filed = |app: &TestApp| {
            let state = app.state();
            async move {
                state
                    .db
                    .call(|c| {
                        Ok(c.prepare(
                            "SELECT interest_id FROM item_interests ORDER BY interest_id",
                        )?
                        .query_map([], |r| r.get::<_, String>(0))?
                        .collect::<Result<Vec<_>, _>>()?)
                    })
                    .await
                    .unwrap()
            }
        };
        assert_eq!(
            filed(&app).await,
            ["gpu"],
            "only the picked ones that are on"
        );

        let (_, s) = app
            .request(
                Method::PATCH,
                &format!("/api/sources/{id}"),
                Some(json!({ "all_interests": true })),
            )
            .await;
        assert_eq!(s["all_interests"], true);
        app.request(Method::POST, &format!("/api/sources/{id}/run"), None)
            .await;
        assert_eq!(filed(&app).await, ["gpu", "rust"]);

        let (status, _) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "hn_search", "config": { "queries": 5 } })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (_, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "hn_search", "config": { "queries": " a \n\nb\na" } })),
            )
            .await;
        assert_eq!(s["config"]["queries"], json!(["a", "b"]));
        assert_eq!(s["all_interests"], true, "every interest unless it picks");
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
        assert_eq!(body["last"]["message"], "2 new, 0 already seen");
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
    async fn a_feed_that_has_not_changed_is_not_read_again() {
        use axum::http::HeaderMap;
        let feed = axum::Router::new().route(
            "/feed.xml",
            axum::routing::get(|headers: HeaderMap| async move {
                if headers.get("if-none-match").is_some_and(|v| v == "\"v1\"") {
                    return (StatusCode::NOT_MODIFIED, [("etag", "\"v1\"")], "").into_response();
                }
                ([("etag", "\"v1\"")], crate::feed::tests::RSS).into_response()
            }),
        );
        use axum::response::IntoResponse;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, feed).await.unwrap() });

        let app = TestApp::new().await;
        let (_, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "rss", "config": { "url": format!("{base}/feed.xml") } })),
            )
            .await;
        let run = format!("/api/sources/{}/run", s["id"]);
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["message"], "2 new, 0 already seen");
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["ok"], true);
        assert_eq!(body["last"]["message"], "no change since the last pull");

        // A new address starts over.
        app.request(
            Method::PATCH,
            &format!("/api/sources/{}", s["id"]),
            Some(json!({ "config": { "url": format!("{base}/feed.xml?again") } })),
        )
        .await;
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["message"], "0 new, 2 already seen");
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
