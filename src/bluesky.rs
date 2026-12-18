//! Bluesky, through its public API (no account or key): posts from people,
//! lists and feeds a source follows. A post that links somewhere is stored
//! as that link, so the same article found on Hacker News is kept once;
//! the post itself is its comments link.

use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::{Map, Value, json};

use crate::feed::clip;
use crate::items::Found;
use crate::{AppState, settings};

/// How long a post's title can be, in characters. A post has no title of
/// its own, so its first line stands in for one.
const TITLE_CHARS: usize = 120;

/// One thing a Bluesky source follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    /// A person's posts, by handle or DID.
    Person(String),
    /// A list's posts: who made it, and its record key.
    List(String, String),
    /// A custom feed's posts: who made it, and its record key.
    Feed(String, String),
}

impl Follow {
    /// Reads one line of a source's follows: a handle (`@alice.bsky.social`
    /// or without the @), a DID, or a bsky.app address for a profile, a list
    /// or a feed, or an `at://` address for a list or a feed.
    pub fn parse(line: &str) -> Result<Self, String> {
        let s = line.trim();
        let bad = || {
            format!("{s:?} isn't a Bluesky handle or a bsky.app address for a person, list or feed")
        };
        let path = if let Some(rest) = s.strip_prefix("at://") {
            let mut p = rest.split('/');
            let (who, coll, key) = (p.next(), p.next(), p.next());
            return match (who, coll, key, p.next()) {
                (Some(w), Some("app.bsky.graph.list"), Some(k), None)
                    if ok_actor(w) && ok_key(k) =>
                {
                    Ok(Follow::List(w.into(), k.into()))
                }
                (Some(w), Some("app.bsky.feed.generator"), Some(k), None)
                    if ok_actor(w) && ok_key(k) =>
                {
                    Ok(Follow::Feed(w.into(), k.into()))
                }
                _ => Err(bad()),
            };
        } else if s.starts_with("https://") || s.starts_with("http://") {
            let u = url::Url::parse(s).map_err(|_| bad())?;
            if !matches!(u.host_str(), Some("bsky.app" | "www.bsky.app")) {
                return Err(bad());
            }
            u.path().trim_matches('/').to_owned()
        } else {
            let who = s.trim_start_matches('@');
            return if ok_actor(who) {
                Ok(Follow::Person(who.to_ascii_lowercase()))
            } else {
                Err(bad())
            };
        };
        let p: Vec<&str> = path.split('/').collect();
        match p.as_slice() {
            ["profile", who] if ok_actor(who) => Ok(Follow::Person(who.to_ascii_lowercase())),
            ["profile", who, "lists", key] if ok_actor(who) && ok_key(key) => {
                Ok(Follow::List(who.to_ascii_lowercase(), (*key).into()))
            }
            ["profile", who, "feed", key] if ok_actor(who) && ok_key(key) => {
                Ok(Follow::Feed(who.to_ascii_lowercase(), (*key).into()))
            }
            _ => Err(bad()),
        }
    }

    /// How the source's cursor names it.
    fn key(&self) -> String {
        match self {
            Follow::Person(who) => who.clone(),
            Follow::List(who, k) => format!("{who}/lists/{k}"),
            Follow::Feed(who, k) => format!("{who}/feed/{k}"),
        }
    }
}

/// A handle (`alice.bsky.social`) or a DID (`did:plc:...`).
fn ok_actor(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("did:") {
        return rest.contains(':')
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '-' | '_' | '%'));
    }
    s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

fn ok_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '~' | ':'))
}

/// A source's follows, one per line or as a list; blank lines dropped,
/// repeats kept once.
pub fn follows_of(v: &Value) -> Result<Vec<String>, String> {
    let raw: Vec<String> = match v {
        Value::Null => Vec::new(),
        Value::String(s) => s.lines().map(str::to_owned).collect(),
        Value::Array(a) => a
            .iter()
            .map(|q| q.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or("config.follows takes a list of handles or bsky.app addresses")?,
        _ => return Err("config.follows takes a list of handles or bsky.app addresses".into()),
    };
    let mut out: Vec<String> = Vec::new();
    for line in raw {
        let line = line.trim().to_owned();
        if line.is_empty() || out.contains(&line) {
            continue;
        }
        Follow::parse(&line)?;
        out.push(line);
    }
    if out.is_empty() {
        return Err(
            "a bluesky source needs config.follows: a handle or a bsky.app address per line".into(),
        );
    }
    Ok(out)
}

struct Ask {
    base: String,
    per_follow: i64,
    reposts: bool,
    max_text: usize,
}

async fn ask(state: &AppState) -> anyhow::Result<Ask> {
    state
        .db
        .call(|c| {
            Ok(Ask {
                base: settings::text(c, "bluesky.api_url")?,
                per_follow: settings::int(c, "bluesky.posts_per_follow")?,
                reposts: settings::get(c, "bluesky.reposts")?.as_bool() == Some(true),
                max_text: settings::int(c, "items.text_chars")?.max(0) as usize,
            })
        })
        .await
}

fn endpoint(base: &str, method: &str) -> anyhow::Result<url::Url> {
    anyhow::ensure!(!base.is_empty(), "set bluesky.api_url to read Bluesky");
    url::Url::parse(&format!("{}/xrpc/{method}", base.trim_end_matches('/')))
        .context("bluesky.api_url isn't a web address")
}

async fn get_json(state: &AppState, url: url::Url, timeout: Duration) -> anyhow::Result<Value> {
    let body = crate::sources::get_text(state, url.as_str(), timeout).await?;
    serde_json::from_str(&body).context("Bluesky sent something kite can't read")
}

/// A handle's DID; a DID stays as it is.
async fn did(state: &AppState, a: &Ask, who: &str, timeout: Duration) -> anyhow::Result<String> {
    if who.starts_with("did:") {
        return Ok(who.to_owned());
    }
    let mut url = endpoint(&a.base, "com.atproto.identity.resolveHandle")?;
    url.query_pairs_mut().append_pair("handle", who);
    let v = get_json(state, url, timeout)
        .await
        .with_context(|| format!("looking up @{who}"))?;
    match v["did"].as_str() {
        Some(d) => Ok(d.to_owned()),
        None => bail!("Bluesky has no one called @{who}"),
    }
}

/// The address a follow's posts come from.
async fn feed_url(
    state: &AppState,
    a: &Ask,
    f: &Follow,
    timeout: Duration,
) -> anyhow::Result<url::Url> {
    let limit = a.per_follow.clamp(1, 100).to_string();
    let mut url = match f {
        Follow::Person(who) => {
            let mut u = endpoint(&a.base, "app.bsky.feed.getAuthorFeed")?;
            u.query_pairs_mut()
                .append_pair("actor", who)
                .append_pair("filter", "posts_no_replies");
            u
        }
        Follow::List(who, key) => {
            let uri = format!(
                "at://{}/app.bsky.graph.list/{key}",
                did(state, a, who, timeout).await?
            );
            let mut u = endpoint(&a.base, "app.bsky.feed.getListFeed")?;
            u.query_pairs_mut().append_pair("list", &uri);
            u
        }
        Follow::Feed(who, key) => {
            let uri = format!(
                "at://{}/app.bsky.feed.generator/{key}",
                did(state, a, who, timeout).await?
            );
            let mut u = endpoint(&a.base, "app.bsky.feed.getFeed")?;
            u.query_pairs_mut().append_pair("feed", &uri);
            u
        }
    };
    url.query_pairs_mut().append_pair("limit", &limit);
    Ok(url)
}

fn ms(s: Option<&str>) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s?)
        .ok()
        .map(|d| d.timestamp_millis())
}

/// The link an external embed points to, if the post has one.
fn external(embed: &Value) -> Option<&Value> {
    let ext = &embed["external"];
    if ext["uri"].as_str().is_some_and(|u| u.starts_with("http")) {
        return Some(ext);
    }
    let media = &embed["media"]["external"];
    media["uri"]
        .as_str()
        .is_some_and(|u| u.starts_with("http"))
        .then_some(media)
}

/// One entry of a feed as an item, or `None` for a reply, a repost when
/// reposts are off, or a post with nothing to show.
fn post(entry: &Value, a: &Ask) -> Option<Found> {
    if !entry["reply"].is_null() || !entry["post"]["record"]["reply"].is_null() {
        return None;
    }
    let repost = entry["reason"]["$type"]
        .as_str()
        .is_some_and(|t| t.ends_with("reasonRepost"));
    if repost && !a.reposts {
        return None;
    }
    let p = &entry["post"];
    let author = &p["author"];
    let handle = author["handle"].as_str()?;
    let rkey = p["uri"].as_str()?.rsplit('/').next()?;
    let post_url = format!("https://bsky.app/profile/{handle}/post/{rkey}");
    let text = p["record"]["text"].as_str().unwrap_or_default().trim();
    let name = author["displayName"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(handle);
    let first_line = text.lines().next().unwrap_or_default().trim();
    let mut found = Found {
        link: post_url.clone(),
        title: clip(first_line, TITLE_CHARS),
        text: clip(text, a.max_text),
        author: name.to_owned(),
        thumbnail: p["embed"]["images"][0]["thumb"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        published_at: ms(p["record"]["createdAt"].as_str()).or(ms(p["indexedAt"].as_str())),
        ..Found::default()
    };
    if let Some(ext) = external(&p["embed"]) {
        let title = ext["title"].as_str().map(str::trim).unwrap_or_default();
        let about = ext["description"]
            .as_str()
            .map(str::trim)
            .unwrap_or_default();
        found.link = ext["uri"].as_str().unwrap_or_default().to_owned();
        found.comments_url = post_url;
        if !title.is_empty() {
            found.title = clip(title, TITLE_CHARS);
        }
        let both = [text, about]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        found.text = clip(&both, a.max_text);
        if let Some(thumb) = ext["thumb"].as_str() {
            found.thumbnail = thumb.to_owned();
        }
    }
    (!found.title.is_empty()).then_some(found)
}

/// Posts from each of `follows` newer than the last pull's newest, as many
/// as `bluesky.posts_per_follow` from each. Returns them with the newest
/// post time per follow, in `cursor`'s shape.
pub async fn read(
    state: &AppState,
    follows: &[String],
    timeout: Duration,
    cursor: &Value,
) -> anyhow::Result<(Vec<Found>, Value)> {
    let a = ask(state).await?;
    let mut out = Vec::new();
    let mut newest = Map::new();
    for line in follows {
        let f = Follow::parse(line).map_err(anyhow::Error::msg)?;
        let key = f.key();
        let since = cursor["newest"][&key].as_i64().unwrap_or(0);
        let url = feed_url(state, &a, &f, timeout)
            .await
            .with_context(|| format!("reading {line}"))?;
        let page = get_json(state, url, timeout)
            .await
            .with_context(|| format!("reading {line}"))?;
        let mut top = since;
        for entry in page["feed"].as_array().into_iter().flatten() {
            let Some(found) = post(entry, &a) else {
                continue;
            };
            let at = found.published_at.unwrap_or(0);
            if at > since || since == 0 {
                top = top.max(at);
                out.push(found);
            }
        }
        newest.insert(key, json!(top));
    }
    Ok((out, json!({ "newest": newest })))
}

#[cfg(test)]
mod tests {
    use super::Follow;
    use crate::testutil::TestApp;
    use axum::extract::Query;
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use std::collections::HashMap;

    #[test]
    fn follows_parse() {
        let p = |s: &str| Follow::parse(s);
        assert_eq!(
            p("@Alice.bsky.social"),
            Ok(Follow::Person("alice.bsky.social".into()))
        );
        assert_eq!(
            p("did:plc:abc123"),
            Ok(Follow::Person("did:plc:abc123".into()))
        );
        assert_eq!(
            p("https://bsky.app/profile/alice.bsky.social"),
            Ok(Follow::Person("alice.bsky.social".into()))
        );
        assert_eq!(
            p("https://bsky.app/profile/alice.bsky.social/lists/3kabc"),
            Ok(Follow::List("alice.bsky.social".into(), "3kabc".into()))
        );
        assert_eq!(
            p("https://bsky.app/profile/did:plc:xyz/feed/whats-hot"),
            Ok(Follow::Feed("did:plc:xyz".into(), "whats-hot".into()))
        );
        assert_eq!(
            p("at://did:plc:xyz/app.bsky.graph.list/3kabc"),
            Ok(Follow::List("did:plc:xyz".into(), "3kabc".into()))
        );
        assert!(p("https://example.com/profile/alice.bsky.social").is_err());
        assert!(p("https://bsky.app/profile/alice.bsky.social/post/3k").is_err());
        assert!(p("alice").is_err());
        assert!(p("at://did:plc:xyz/app.bsky.feed.post/3k").is_err());
    }

    async fn fake_bsky() -> String {
        let feed = |handle: &str| {
            json!({ "feed": [
                { "post": {
                    "uri": format!("at://did:plc:{handle}/app.bsky.feed.post/p1"),
                    "author": { "handle": handle, "displayName": "Alice" },
                    "record": { "text": "Fast attention kernels\nA long thread.", "createdAt": "2026-12-17T10:00:00Z" },
                    "indexedAt": "2026-12-17T10:00:01Z" } },
                { "post": {
                    "uri": format!("at://did:plc:{handle}/app.bsky.feed.post/p2"),
                    "author": { "handle": handle },
                    "record": { "text": "Worth a read", "createdAt": "2026-12-17T09:00:00Z" },
                    "embed": { "$type": "app.bsky.embed.external#view", "external": {
                        "uri": "https://blog.example/flash", "title": "FlashAttention 4",
                        "description": "How it works", "thumb": "https://cdn.example/t.jpg" } } } },
                { "post": {
                    "uri": format!("at://did:plc:{handle}/app.bsky.feed.post/p3"),
                    "author": { "handle": "someone.else" },
                    "record": { "text": "A repost", "createdAt": "2026-12-17T08:00:00Z" } },
                  "reason": { "$type": "app.bsky.feed.defs#reasonRepost" } },
                { "post": {
                    "uri": format!("at://did:plc:{handle}/app.bsky.feed.post/p4"),
                    "author": { "handle": handle },
                    "record": { "text": "a reply", "createdAt": "2026-12-17T07:00:00Z",
                                "reply": { "root": {}, "parent": {} } } } },
            ]})
        };
        let app = axum::Router::new()
            .route(
                "/xrpc/app.bsky.feed.getAuthorFeed",
                axum::routing::get(move |Query(q): Query<HashMap<String, String>>| async move {
                    assert_eq!(q["filter"], "posts_no_replies");
                    axum::Json(feed(&q["actor"]))
                }),
            )
            .route(
                "/xrpc/com.atproto.identity.resolveHandle",
                axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
                    axum::Json(json!({ "did": format!("did:plc:{}", q["handle"].replace('.', "-")) }))
                }),
            )
            .route(
                "/xrpc/app.bsky.feed.getListFeed",
                axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
                    assert_eq!(q["list"], "at://did:plc:bob-example/app.bsky.graph.list/3kl");
                    axum::Json(json!({ "feed": [{ "post": {
                        "uri": "at://did:plc:carol/app.bsky.feed.post/c1",
                        "author": { "handle": "carol.example" },
                        "record": { "text": "From the list", "createdAt": "2026-12-17T11:00:00Z" } } }] }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    async fn add(app: &TestApp, follows: Value) -> (StatusCode, Value) {
        app.request(
            Method::POST,
            "/api/sources",
            Some(json!({ "kind": "bluesky", "config": { "follows": follows } })),
        )
        .await
    }

    #[tokio::test]
    async fn reads_people_and_lists() {
        let app = TestApp::new().await;
        let base = fake_bsky().await;
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "bluesky.api_url": base })),
        )
        .await;

        let (status, body) = add(&app, json!("nobody")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let (status, body) = add(&app, json!("")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

        let (status, s) = add(
            &app,
            json!("@alice.example\nhttps://bsky.app/profile/bob.example/lists/3kl\n"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        assert_eq!(
            s["config"]["follows"],
            json!([
                "@alice.example",
                "https://bsky.app/profile/bob.example/lists/3kl"
            ])
        );
        let run = format!("/api/sources/{}/run", s["id"]);
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["message"], "3 new, 0 already seen", "{body}");

        let rows: Vec<(String, String, String, String)> =
            app.state()
                .db
                .call(|c| {
                    Ok(c.prepare(
                        "SELECT title, link, comments_url, author FROM items ORDER BY title",
                    )?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<Result<_, _>>()?)
                })
                .await
                .unwrap();
        assert_eq!(
            rows,
            [
                (
                    "Fast attention kernels".into(),
                    "https://bsky.app/profile/alice.example/post/p1".into(),
                    "".into(),
                    "Alice".into()
                ),
                (
                    "FlashAttention 4".into(),
                    "https://blog.example/flash".into(),
                    "https://bsky.app/profile/alice.example/post/p2".into(),
                    "alice.example".into()
                ),
                (
                    "From the list".into(),
                    "https://bsky.app/profile/carol.example/post/c1".into(),
                    "".into(),
                    "carol.example".into()
                ),
            ]
        );

        // The next pull asks again but keeps only what's newer.
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["message"], "0 new, 0 already seen", "{body}");

        // Reposts come in when the setting says so.
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "bluesky.reposts": true })),
        )
        .await;
        let (_, s2) = add(&app, json!("alice.example")).await;
        let (_, body) = app
            .request(
                Method::POST,
                &format!("/api/sources/{}/run", s2["id"]),
                None,
            )
            .await;
        assert_eq!(body["last"]["message"], "1 new, 2 already seen", "{body}");
    }
}
