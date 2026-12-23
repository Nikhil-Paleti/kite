//! Settings: everything you tune, kept in the database and changed in the
//! app, never fixed in code. Each setting is declared once in [`ALL`] with
//! its kind, its first-run value and what it's for; the database holds only
//! the ones you changed.
//!
//! Secrets (tokens, API keys) can be set and cleared but are never sent
//! back: reading one says only whether it is set.
//!
//! `GET /api/settings` lists every setting; `PATCH /api/settings` with
//! `{"key": value, ...}` changes several at once, all or nothing. `null`
//! puts a setting back to its first-run value.

use axum::extract::State;
use axum::routing;
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms};

/// What a setting holds, and what it accepts.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Any text.
    Text,
    /// An `http` or `https` address, or empty for none.
    Url,
    /// A whole number between `min` and `max`.
    Int { min: i64, max: i64 },
    /// `true` or `false`.
    Bool,
    /// One of a fixed list of words.
    Choice(&'static [&'static str]),
    /// Text that is never sent back, like a token or an API key.
    Secret,
}

/// One setting: its key, kind, first-run value and what it's for.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub key: &'static str,
    pub kind: Kind,
    /// The value before you change it, as JSON text.
    pub default: &'static str,
    pub about: &'static str,
}

/// Every setting kite has. New ones are added here, with a first-run value
/// that works or does nothing (empty, off), never a guess about you.
pub const ALL: &[Setting] = &[
    Setting {
        key: "ideas.by",
        kind: Kind::Choice(&["agent", "api", "off"]),
        default: r#""agent""#,
        about: "Who makes ideas. agent: an agent you run does it over kite's MCP server (week_items, then save_ideas). api: kite does it every ideas.every_days through the API set under analysis. off: nobody.",
    },
    Setting {
        key: "ideas.week_days",
        kind: Kind::Int { min: 1, max: 90 },
        default: "7",
        about: "How many days back the ideas run looks, in days.",
    },
    Setting {
        key: "ideas.every_days",
        kind: Kind::Int { min: 1, max: 90 },
        default: "7",
        about: "When ideas.by is api: how often kite asks the model for ideas, in days.",
    },
    Setting {
        key: "ideas.per_interest",
        kind: Kind::Int { min: 0, max: 20 },
        default: "3",
        about: "When ideas.by is api: the most ideas kite asks for per interest each time. 0 asks for none.",
    },
    Setting {
        key: "ideas.items_considered",
        kind: Kind::Int { min: 1, max: 200 },
        default: "30",
        about: "How many of an interest's best-scored items of the week go into making its ideas.",
    },
    Setting {
        key: "feed.min_score",
        kind: Kind::Int { min: 0, max: 10 },
        default: "5",
        about: "The lowest score (0 to 10) an analyzed item needs to show in Today. Items not analyzed yet are listed below them.",
    },
    Setting {
        key: "feed.today_hours",
        kind: Kind::Int { min: 1, max: 720 },
        default: "24",
        about: "How far back Today looks, in hours.",
    },
    Setting {
        key: "feed.rank_weight_percent",
        kind: Kind::Int { min: 0, max: 100 },
        default: "30",
        about: "How much the order you rank your interests in counts in Today, in percent. At 0 Today goes by score alone; at 100 an item under your last-ranked interest counts for nothing beside the same score under your first.",
    },
    Setting {
        key: "http.timeout_seconds",
        kind: Kind::Int {
            min: 1,
            max: crate::fetch::MAX_SECONDS,
        },
        default: "30",
        about: "How long kite waits for another site (a feed, an API) before giving up, in seconds.",
    },
    Setting {
        key: "http.max_kb",
        kind: Kind::Int {
            min: 64,
            max: crate::fetch::MAX_KB,
        },
        default: "8192",
        about: "The most kite reads from another site in one answer, in KB. A feed or page that sends more fails rather than being read in part.",
    },
    Setting {
        key: "http.max_redirects",
        kind: Kind::Int {
            min: 0,
            max: crate::fetch::MAX_REDIRECTS,
        },
        default: "5",
        about: "How many redirects kite follows before giving up. Each one is checked like the first address.",
    },
    Setting {
        key: "http.private_addresses",
        kind: Kind::Bool,
        default: "false",
        about: "Let kite reach this machine and private networks (like 192.168.x.x, 10.x.x.x or a tailnet) for feeds, sources and shared links. Off keeps a link or a redirect from making kite reach inside the network it runs on. A fetch service walled off by systemd refuses them whatever this says.",
    },
    Setting {
        key: "sources.default_minutes",
        kind: Kind::Int { min: 1, max: 10080 },
        default: "60",
        about: "How often a new source is read, in minutes. Each source can change its own.",
    },
    Setting {
        key: "sources.max_backoff_minutes",
        kind: Kind::Int { min: 1, max: 10080 },
        default: "1440",
        about: "The longest kite waits before trying a failing source again, in minutes. It waits twice as long after each failure in a row, up to this.",
    },
    Setting {
        key: "noise.blocked_domains",
        kind: Kind::Text,
        default: r#""""#,
        about: "Sites kite drops items from, separated by commas or new lines, like example.com. Subdomains count too.",
    },
    Setting {
        key: "noise.blocked_words",
        kind: Kind::Text,
        default: r#""""#,
        about: "Words or phrases that drop an item when its title or text has them, separated by commas or new lines.",
    },
    Setting {
        key: "noise.hn_min_points",
        kind: Kind::Int {
            min: 0,
            max: 100000,
        },
        default: "0",
        about: "Hacker News stories with fewer points than this are dropped. 0 keeps them all.",
    },
    Setting {
        key: "hn.api_url",
        kind: Kind::Url,
        default: r#""https://hn.algolia.com/api/v1""#,
        about: "The Hacker News search API kite reads the front page and searches from.",
    },
    Setting {
        key: "hn.results_per_search",
        kind: Kind::Int { min: 1, max: 1000 },
        default: "20",
        about: "How many stories kite takes from the front page, and from each search for a watch term.",
    },
    Setting {
        key: "hn.search_days",
        kind: Kind::Int { min: 1, max: 365 },
        default: "7",
        about: "How far back a Hacker News search looks, in days.",
    },
    Setting {
        key: "bluesky.api_url",
        kind: Kind::Url,
        default: r#""https://public.api.bsky.app""#,
        about: "The Bluesky API kite reads posts from. The public one needs no account.",
    },
    Setting {
        key: "bluesky.posts_per_follow",
        kind: Kind::Int { min: 1, max: 100 },
        default: "30",
        about: "How many of the newest posts kite asks for from each person, list or feed a Bluesky source follows.",
    },
    Setting {
        key: "bluesky.reposts",
        kind: Kind::Bool,
        default: "false",
        about: "Keep reposts from the people a Bluesky source follows, not only their own posts. Replies are always left out.",
    },
    Setting {
        key: "hf.api_url",
        kind: Kind::Url,
        default: r#""https://huggingface.co/api""#,
        about: "The Hugging Face API kite reads daily papers from.",
    },
    Setting {
        key: "hf.papers_per_day",
        kind: Kind::Int { min: 1, max: 500 },
        default: "50",
        about: "How many of the day's papers kite takes from Hugging Face.",
    },
    Setting {
        key: "youtube.api_key",
        kind: Kind::Secret,
        default: r#""""#,
        about: "A YouTube Data API key, for youtube_search sources. Channel feeds (rss) don't need one.",
    },
    Setting {
        key: "youtube.api_url",
        kind: Kind::Url,
        default: r#""https://www.googleapis.com/youtube/v3""#,
        about: "The YouTube Data API kite searches. Changing it clears youtube.api_key, unless you set a new key with it.",
    },
    Setting {
        key: "youtube.daily_calls",
        kind: Kind::Int { min: 0, max: 10000 },
        default: "100",
        about: "The most YouTube searches kite makes in a day (UTC). Each costs 100 of the key's daily quota units.",
    },
    Setting {
        key: "youtube.results_per_search",
        kind: Kind::Int { min: 1, max: 50 },
        default: "10",
        about: "How many videos each YouTube search takes.",
    },
    Setting {
        key: "youtube.search_days",
        kind: Kind::Int { min: 1, max: 365 },
        default: "7",
        about: "How far back a YouTube search looks, in days.",
    },
    Setting {
        key: "items.text_chars",
        kind: Kind::Int {
            min: 0,
            max: 100000,
        },
        default: "2000",
        about: "How much of an item's text kite keeps, in characters, for reading and analysis.",
    },
    Setting {
        key: "items.keep_days",
        kind: Kind::Int { min: 0, max: 36500 },
        default: "90",
        about: "How many days kite keeps items you haven't saved. 0 keeps them forever.",
    },
    Setting {
        key: "share.read_pages",
        kind: Kind::Bool,
        default: "true",
        about: "Read a shared link's page for its title and text, so it's analyzed on what it says.",
    },
    Setting {
        key: "share.x_oembed_url",
        kind: Kind::Url,
        default: "\"https://publish.x.com/oembed\"",
        about: "X's oEmbed endpoint, which gives a shared X post's text with no key. Empty keeps X posts as links only.",
    },
    Setting {
        key: "share.page_kb",
        kind: Kind::Int {
            min: 16,
            max: 20480,
        },
        default: "1024",
        about: "The most of a shared page kite reads, in KB.",
    },
    Setting {
        key: "analysis.endpoint_url",
        kind: Kind::Url,
        default: r#""""#,
        about: "For kite's own analysis: the base address of any OpenAI-compatible API, like https://api.example.com/v1. kite posts to its /chat/completions. Empty: only agents over MCP analyze. Changing it clears analysis.endpoint_key, unless you set a new key with it.",
    },
    Setting {
        key: "analysis.endpoint_key",
        kind: Kind::Secret,
        default: r#""""#,
        about: "The API key, sent as a bearer token. Empty for an API that needs none.",
    },
    Setting {
        key: "analysis.model",
        kind: Kind::Text,
        default: r#""""#,
        about: "The model name the API expects.",
    },
    Setting {
        key: "analysis.every_minutes",
        kind: Kind::Int { min: 1, max: 10080 },
        default: "60",
        about: "How often kite analyzes what's waiting through the API, in minutes.",
    },
    Setting {
        key: "analysis.batch_size",
        kind: Kind::Int { min: 1, max: 100 },
        default: "20",
        about: "How many items an analyzer takes at a time: one request to the API, or one batch for an agent.",
    },
    Setting {
        key: "analysis.daily_items",
        kind: Kind::Int {
            min: 0,
            max: 1000000,
        },
        default: "300",
        about: "The most items kite sends to the API in a day (UTC), to cap what it costs. 0 sends none.",
    },
    Setting {
        key: "analysis.lease_minutes",
        kind: Kind::Int { min: 1, max: 1440 },
        default: "30",
        about: "How long an analyzer holds a batch of items before they go back to the queue, in minutes.",
    },
    Setting {
        key: "analysis.feedback_examples",
        kind: Kind::Int { min: 0, max: 100 },
        default: "10",
        about: "How many liked and how many disliked titles per interest an analyzer sees, to learn your taste.",
    },
];

/// Addresses and the keys sent to them. When an address changes, the key
/// stored for the old one is cleared, unless the same change sets a new
/// key: otherwise a stored key would go to whatever host is typed next.
pub const KEYS_FOR: &[(&str, &str)] = &[
    ("analysis.endpoint_url", "analysis.endpoint_key"),
    ("youtube.api_url", "youtube.api_key"),
];

fn find<'a>(all: &'a [Setting], key: &str) -> Option<&'a Setting> {
    all.iter().find(|s| s.key == key)
}

fn default_of(s: &Setting) -> Value {
    serde_json::from_str(s.default).expect("a setting's default is JSON")
}

/// Checks `value` against `kind` and returns it as stored, or says what's
/// wrong in words for the person who typed it.
fn check(s: &Setting, value: Value) -> Result<Value, String> {
    let key = s.key;
    match s.kind {
        Kind::Text | Kind::Secret => match value {
            Value::String(t) => Ok(Value::String(t.trim().to_owned())),
            _ => Err(format!("{key} takes text")),
        },
        Kind::Url => match value {
            Value::String(t) => {
                let t = t.trim().trim_end_matches('/');
                let ok = t.is_empty()
                    || ((t.starts_with("https://") || t.starts_with("http://"))
                        && !t.contains(char::is_whitespace)
                        && t.split_once("://")
                            .is_some_and(|(_, rest)| !rest.is_empty()));
                if ok {
                    Ok(Value::String(t.to_owned()))
                } else {
                    Err(format!("{key} takes an http or https address"))
                }
            }
            _ => Err(format!("{key} takes an http or https address")),
        },
        Kind::Int { min, max } => match value.as_i64() {
            Some(n) if (min..=max).contains(&n) => Ok(json!(n)),
            _ => Err(format!("{key} takes a whole number from {min} to {max}")),
        },
        Kind::Bool => match value {
            Value::Bool(_) => Ok(value),
            _ => Err(format!("{key} takes true or false")),
        },
        Kind::Choice(options) => match value.as_str() {
            Some(v) if options.contains(&v) => Ok(value),
            _ => Err(format!("{key} takes one of: {}", options.join(", "))),
        },
    }
}

/// A setting's current value, secrets included: for kite's own use, never
/// for an answer. Unknown keys are a bug, so they panic in tests.
pub fn get(c: &Connection, key: &str) -> rusqlite::Result<Value> {
    get_in(c, ALL, key)
}

fn get_in(c: &Connection, all: &[Setting], key: &str) -> rusqlite::Result<Value> {
    let s = find(all, key).unwrap_or_else(|| panic!("no setting {key:?}"));
    let stored: Option<String> = c
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(stored
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| default_of(s)))
}

/// A text setting's value.
pub fn text(c: &Connection, key: &str) -> rusqlite::Result<String> {
    Ok(get(c, key)?.as_str().unwrap_or_default().to_owned())
}

/// A list setting's entries: split on commas and new lines, trimmed,
/// empty ones dropped.
pub fn words(c: &Connection, key: &str) -> rusqlite::Result<Vec<String>> {
    Ok(text(c, key)?
        .split([',', '\n'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect())
}

/// A number setting's value.
pub fn int(c: &Connection, key: &str) -> rusqlite::Result<i64> {
    Ok(get(c, key)?.as_i64().unwrap_or_default())
}

/// Every setting as the API shows it: secrets say only whether they're set.
fn list_in(c: &Connection, all: &[Setting]) -> rusqlite::Result<Vec<Value>> {
    all.iter()
        .map(|s| {
            let value = get_in(c, all, s.key)?;
            let mut row = json!({ "key": s.key, "about": s.about });
            let (kind, extra) = match s.kind {
                Kind::Text => ("text", None),
                Kind::Url => ("url", None),
                Kind::Int { min, max } => ("int", Some(json!({ "min": min, "max": max }))),
                Kind::Bool => ("bool", None),
                Kind::Choice(options) => ("choice", Some(json!({ "options": options }))),
                Kind::Secret => ("secret", None),
            };
            row["kind"] = json!(kind);
            if let Some(Value::Object(extra)) = extra {
                row.as_object_mut().unwrap().extend(extra);
            }
            if matches!(s.kind, Kind::Secret) {
                row["set"] = json!(value.as_str().is_some_and(|v| !v.is_empty()));
            } else {
                row["value"] = value;
                row["default"] = default_of(s);
            }
            Ok(row)
        })
        .collect()
}

/// Changes several settings at once, all or nothing. `null` puts one back
/// to its first-run value. Changing an address in `keys_for` clears its
/// key, unless the same change sets the key too.
fn change_in(
    c: &mut Connection,
    all: &[Setting],
    keys_for: &[(&'static str, &'static str)],
    changes: Map<String, Value>,
) -> ApiResult<()> {
    let mut checked: Vec<(&'static str, Option<Value>)> = Vec::with_capacity(changes.len());
    for (key, value) in changes {
        let s = find(all, &key)
            .ok_or_else(|| ApiError::BadRequest(format!("kite has no setting {key:?}")))?;
        let value = match value {
            Value::Null => None,
            v => Some(check(s, v).map_err(ApiError::BadRequest)?),
        };
        checked.push((s.key, value));
    }
    for (url, key) in keys_for {
        let Some((_, to)) = checked.iter().find(|(k, _)| k == url) else {
            continue;
        };
        if checked.iter().any(|(k, _)| k == key) {
            continue;
        }
        let s = find(all, url).expect("keys_for names settings");
        let to = to.clone().unwrap_or_else(|| default_of(s));
        let from = get_in(c, all, url).map_err(anyhow::Error::from)?;
        if from != to {
            checked.push((key, None));
        }
    }
    let tx = c.transaction().map_err(anyhow::Error::from)?;
    let now = now_ms();
    for (key, value) in checked {
        match value {
            None => tx.execute("DELETE FROM settings WHERE key = ?1", [key]),
            Some(v) => tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value,
                     updated_at = excluded.updated_at",
                params![key, v.to_string(), now],
            ),
        }
        .map_err(anyhow::Error::from)?;
    }
    tx.commit().map_err(anyhow::Error::from)?;
    Ok(())
}

/// Every setting as the API and MCP show it: secrets say only whether
/// they're set.
pub fn rows(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    list_in(c, ALL)
}

/// Changes settings as `PATCH /api/settings` does, all or nothing, with
/// the key guard.
pub fn change(c: &mut Connection, changes: Map<String, Value>) -> ApiResult<()> {
    change_in(c, ALL, KEYS_FOR, changes)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/settings", routing::get(list).patch(patch))
}

async fn list(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = state.db.call(|c| Ok(rows(c)?)).await?;
    Ok(Json(json!({ "settings": rows })))
}

async fn patch(
    State(state): State<AppState>,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    state
        .db
        .call(move |c| change(c, body).map_err(anyhow::Error::from))
        .await?;
    list(State(state)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    const TEST: &[Setting] = &[
        Setting {
            key: "a.text",
            kind: Kind::Text,
            default: r#""""#,
            about: "",
        },
        Setting {
            key: "a.url",
            kind: Kind::Url,
            default: r#""""#,
            about: "",
        },
        Setting {
            key: "a.int",
            kind: Kind::Int { min: 1, max: 60 },
            default: "15",
            about: "",
        },
        Setting {
            key: "a.bool",
            kind: Kind::Bool,
            default: "false",
            about: "",
        },
        Setting {
            key: "a.choice",
            kind: Kind::Choice(&["off", "on"]),
            default: r#""off""#,
            about: "",
        },
        Setting {
            key: "a.secret",
            kind: Kind::Secret,
            default: r#""""#,
            about: "",
        },
    ];

    const TEST_KEYS: &[(&str, &str)] = &[("a.url", "a.secret")];

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../migrations/001_settings.sql"))
            .unwrap();
        c
    }

    fn change(c: &mut Connection, body: Value) -> Result<(), String> {
        change_in(c, TEST, TEST_KEYS, body.as_object().unwrap().clone()).map_err(|e| e.to_string())
    }

    #[test]
    fn every_default_is_valid() {
        for s in ALL.iter().chain(TEST) {
            assert_eq!(check(s, default_of(s)), Ok(default_of(s)), "{}", s.key);
        }
        let mut keys: Vec<_> = ALL.iter().map(|s| s.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ALL.len(), "keys are unique");
    }

    #[test]
    fn unset_settings_have_their_default() {
        let c = conn();
        assert_eq!(get_in(&c, TEST, "a.int").unwrap(), json!(15));
        assert_eq!(get_in(&c, TEST, "a.choice").unwrap(), json!("off"));
    }

    #[test]
    fn changes_are_checked_and_all_or_nothing() {
        let mut c = conn();
        change(&mut c, json!({"a.int": 30, "a.url": "https://x.example/"})).unwrap();
        assert_eq!(get_in(&c, TEST, "a.int").unwrap(), json!(30));
        assert_eq!(
            get_in(&c, TEST, "a.url").unwrap(),
            json!("https://x.example"),
            "no trailing slash"
        );
        for bad in [
            json!({"a.int": 0}),
            json!({"a.int": 61}),
            json!({"a.int": "30"}),
            json!({"a.url": "ftp://x"}),
            json!({"a.url": "https://"}),
            json!({"a.bool": "yes"}),
            json!({"a.choice": "maybe"}),
            json!({"a.text": 3}),
            json!({"nope": 1}),
        ] {
            assert!(change(&mut c, bad.clone()).is_err(), "{bad}");
        }
        // One bad value stops the good one beside it.
        assert!(change(&mut c, json!({"a.int": 45, "a.bool": "x"})).is_err());
        assert_eq!(get_in(&c, TEST, "a.int").unwrap(), json!(30));
        // null puts it back.
        change(&mut c, json!({"a.int": null})).unwrap();
        assert_eq!(get_in(&c, TEST, "a.int").unwrap(), json!(15));
    }

    #[test]
    fn secrets_are_never_listed() {
        let mut c = conn();
        let shown = |c: &Connection| {
            list_in(c, TEST)
                .unwrap()
                .into_iter()
                .find(|r| r["key"] == "a.secret")
                .unwrap()
        };
        assert_eq!(shown(&c)["set"], false);
        change(&mut c, json!({"a.secret": "sk-very-secret"})).unwrap();
        let row = shown(&c);
        assert_eq!(row["set"], true);
        assert!(!row.to_string().contains("sk-very-secret"), "{row}");
        assert_eq!(
            get_in(&c, TEST, "a.secret").unwrap(),
            json!("sk-very-secret")
        );
        change(&mut c, json!({"a.secret": ""})).unwrap();
        assert_eq!(shown(&c)["set"], false);
    }

    #[test]
    fn every_key_guard_names_an_address_and_a_secret() {
        for (url, key) in KEYS_FOR {
            assert!(matches!(find(ALL, url).unwrap().kind, Kind::Url), "{url}");
            assert!(
                matches!(find(ALL, key).unwrap().kind, Kind::Secret),
                "{key}"
            );
        }
    }

    #[test]
    fn a_new_address_clears_the_old_key() {
        let mut c = conn();
        let key = |c: &Connection| get_in(c, TEST, "a.secret").unwrap();
        change(
            &mut c,
            json!({"a.url": "https://api.example", "a.secret": "sk-1"}),
        )
        .unwrap();
        assert_eq!(key(&c), json!("sk-1"), "set together, both stay");

        change(&mut c, json!({"a.url": "https://api.example/"})).unwrap();
        assert_eq!(key(&c), json!("sk-1"), "the same address keeps the key");
        change(&mut c, json!({"a.int": 20})).unwrap();
        assert_eq!(key(&c), json!("sk-1"), "other settings keep the key");

        change(&mut c, json!({"a.url": "https://other.example"})).unwrap();
        assert_eq!(key(&c), json!(""), "a new address clears the key");

        change(
            &mut c,
            json!({"a.url": "https://third.example", "a.secret": "sk-3"}),
        )
        .unwrap();
        assert_eq!(key(&c), json!("sk-3"), "a key sent with the address stays");

        change(&mut c, json!({"a.url": null})).unwrap();
        assert_eq!(key(&c), json!(""), "putting the address back clears it too");

        assert!(
            change(&mut c, json!({"a.url": "ftp://x", "a.int": 20})).is_err()
                && key(&c) == json!(""),
            "a refused change clears nothing"
        );
    }

    #[tokio::test]
    async fn the_api_lists_and_changes_settings() {
        let app = TestApp::new().await;
        let (status, body) = app.get("/api/settings").await;
        assert_eq!(status, StatusCode::OK);
        let rows = body["settings"].as_array().unwrap();
        assert_eq!(rows.len(), ALL.len());
        let hours = rows
            .iter()
            .find(|r| r["key"] == "feed.today_hours")
            .unwrap();
        assert_eq!(hours["value"], 24);
        assert_eq!(hours["min"], 1);

        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({"feed.today_hours": 30, "youtube.api_key": "tok-123456"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(!body.to_string().contains("tok-123456"));
        let (_, body) = app.get("/api/settings").await;
        let rows = body["settings"].as_array().unwrap();
        let get = |k: &str| rows.iter().find(|r| r["key"] == k).unwrap().clone();
        assert_eq!(get("feed.today_hours")["value"], 30);
        assert_eq!(get("youtube.api_key")["set"], true);

        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({"feed.today_hours": 0})),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("from 1 to 720")
        );
    }

    #[tokio::test]
    async fn read_tokens_cannot_change_settings() {
        let app = TestApp::with_proxy().await;
        let read = [
            ("x-auth-user", "Nikhil"),
            ("x-auth-agent", "feed-reader"),
            ("x-auth-scope", "read"),
        ];
        let (status, _) = app
            .request_with(Method::GET, "/api/settings", None, &read)
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = app
            .request_with(
                Method::PATCH,
                "/api/settings",
                Some(json!({"feed.today_hours": 5})),
                &read,
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}
