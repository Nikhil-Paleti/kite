//! Links you share with kite: from its Add link button, your phone's share
//! sheet, a bookmarklet or a shortcut. They go into a source of their own,
//! Shared, which kite makes the first time you share something. Shared
//! feeds every interest that's on unless you pick some on its page, so its
//! links are analyzed and shown in Today and All like any source's. Sharing
//! doesn't save a link; save it like any other item.
//!
//! `POST /api/shared` takes `{url, title?, text?}` and answers with the
//! item, whether it was new, the Shared source's id, and how reading its
//! page went. It needs a caller that can write. When the title or text is
//! missing, kite reads the page for them (see [`crate::page`]); a page it
//! can't read still leaves the link. A link kite already had is kept as it
//! was, and its page isn't read again.

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::items::{self, Found, Rules};
use crate::page::Page;
use crate::{AppState, canon, now_ms, settings, sources};

/// The kind of the source shared links go into.
pub const KIND: &str = "shared";

/// The longest title kite keeps for a shared link.
const TITLE_CHARS: usize = 300;

/// The Shared source's id, made the first time it's needed.
pub fn source(c: &Connection, now: i64) -> rusqlite::Result<i64> {
    let found = c
        .query_row(
            "SELECT id FROM sources WHERE kind = ?1 ORDER BY id LIMIT 1",
            [KIND],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    let every = settings::int(c, "sources.default_minutes").unwrap_or(60);
    c.execute(
        "INSERT INTO sources (kind, name, config, all_interests, every_minutes, created_at)
         VALUES (?1, 'Shared', '{}', 1, ?2, ?3)",
        params![KIND, every.max(1), now],
    )?;
    Ok(c.last_insert_rowid())
}

/// A link someone shared, as it arrived.
#[derive(Debug, Default, Deserialize)]
pub struct Link {
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
}

impl Link {
    /// The address, trimmed, if it's one kite can store.
    pub fn address(&self) -> Result<String, String> {
        let url = self.url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || canon::canonical(url).is_none()
        {
            return Err("kite takes an http or https address".into());
        }
        Ok(url.to_owned())
    }
}

/// Stores a shared link in the Shared source. Noise rules don't apply:
/// you picked it. Returns the item, whether it was new, and the source.
pub fn store(c: &mut Connection, found: Found, now: i64) -> anyhow::Result<Value> {
    let id = source(c, now)?;
    let Some(s) = sources::load(c, id)? else {
        anyhow::bail!("the Shared source went away");
    };
    let interests = sources::feeds(c, &s)?;
    let max_text = settings::int(c, "items.text_chars")?.max(0) as usize;
    let url = canon::canonical(&found.link)
        .ok_or_else(|| ApiError::BadRequest("kite takes an http or https address".into()))?;
    let found = Found {
        title: crate::feed::clip(found.title.trim(), TITLE_CHARS),
        text: crate::feed::clip(found.text.trim(), max_text),
        ..found
    };
    let from = items::From {
        source_id: Some(id),
        kind: KIND,
        interests: &interests,
    };
    let stored = items::store(c, &from, vec![found], &Rules::default(), now)?;
    let message = if stored.new > 0 {
        "added a link"
    } else {
        "added a link kite already had"
    };
    c.execute(
        "UPDATE sources SET fails = 0, last_at = ?2, last_ok = 1, last_message = ?3 WHERE id = ?1",
        params![id, now, message],
    )?;
    let item_id: i64 = c.query_row("SELECT id FROM items WHERE url = ?1", [&url], |r| r.get(0))?;
    Ok(json!({
        "item": items::get(c, item_id)?,
        "new": stored.new > 0,
        "source": id,
    }))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/shared", post(share))
}

async fn share(State(state): State<AppState>, Json(link): Json<Link>) -> ApiResult<Json<Value>> {
    Ok(Json(share_link(&state, link).await?))
}

/// Shares a link into the Shared source, reading its page when the title
/// or text is missing. Returns the item, whether it was new, the source and
/// how reading the page went.
pub async fn share_link(state: &AppState, link: Link) -> ApiResult<Value> {
    let url = link.address().map_err(ApiError::BadRequest)?;
    let title = link
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    let text = link.text.unwrap_or_default().trim().to_owned();
    let key = canon::canonical(&url).unwrap_or_default();
    let had = state
        .db
        .call(move |c| {
            Ok(
                c.query_row("SELECT 1 FROM items WHERE url = ?1", [&key], |_| Ok(()))
                    .optional()?
                    .is_some(),
            )
        })
        .await?;
    let (page, read) = if had {
        (
            Page::default(),
            json!({ "ok": false, "message": "kite already had it" }),
        )
    } else if title.is_some() && !text.is_empty() {
        (
            Page::default(),
            json!({ "ok": false, "message": "the title and text came with it" }),
        )
    } else {
        match crate::page::read(state, &url).await {
            Ok(p) => (p, json!({ "ok": true, "message": "read the page" })),
            Err(why) => (Page::default(), json!({ "ok": false, "message": why })),
        }
    };
    let found = Found {
        title: title
            .or_else(|| Some(page.title).filter(|t| !t.is_empty()))
            .unwrap_or_else(|| url.clone()),
        text: if text.is_empty() { page.text } else { text },
        author: page.author,
        link: url,
        ..Found::default()
    };
    let mut out = state.db.call(move |c| store(c, found, now_ms())).await?;
    out["page"] = read;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    /// A test server that reads no pages.
    async fn quiet() -> TestApp {
        let app = TestApp::new().await;
        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/settings",
                Some(json!({ "share.read_pages": false })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        app
    }

    #[tokio::test]
    async fn a_shared_link_goes_into_shared_not_saved() {
        let app = quiet().await;
        let (status, body) = app
            .request(
                Method::POST,
                "/api/shared",
                Some(
                    json!({ "url": " https://blog.example/post?utm_source=x ", "title": "A post" }),
                ),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["new"], true);
        assert_eq!(body["item"]["title"], "A post");
        assert_eq!(body["item"]["kind"], "shared");
        assert_eq!(body["item"]["saved"], false, "sharing doesn't save it");
        let source = body["source"].as_i64().unwrap();

        // One Shared source, made once, never pulled on a schedule.
        let (_, list) = app.request(Method::GET, "/api/sources", None).await;
        let shared: Vec<&Value> = list["sources"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "shared")
            .collect();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0]["id"], source);
        assert_eq!(shared[0]["name"], "Shared");
        assert_eq!(shared[0]["last"]["message"], "added a link");

        // The same link again is kept as it was; no second source.
        let (status, again) = app
            .request(
                Method::POST,
                "/api/shared",
                Some(json!({ "url": "https://blog.example/post" })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{again}");
        assert_eq!(again["new"], false);
        assert_eq!(again["source"], source);
        assert_eq!(again["item"]["id"], body["item"]["id"]);
        assert_eq!(again["item"]["title"], "A post");

        // Without a title the address stands in.
        let (_, bare) = app
            .request(
                Method::POST,
                "/api/shared",
                Some(json!({ "url": "https://other.example/x" })),
            )
            .await;
        assert_eq!(bare["item"]["title"], "https://other.example/x");

        let (status, run) = app
            .request(Method::POST, &format!("/api/sources/{source}/run"), None)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{run}");
    }

    #[tokio::test]
    async fn shared_takes_web_addresses_only_and_isnt_added_by_hand() {
        let app = quiet().await;
        for url in ["", "notes", "ftp://a.example/x", "javascript:alert(1)"] {
            let (status, body) = app
                .request(Method::POST, "/api/shared", Some(json!({ "url": url })))
                .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {body}");
        }
        let (status, body) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "shared", "name": "Mine" })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    #[tokio::test]
    async fn a_shared_link_feeds_the_interests_that_are_on() {
        let app = quiet().await;
        for (name, why) in [("GPU kernels", "I write them"), ("Rust", "I use it")] {
            let (status, body) = app
                .request(
                    Method::POST,
                    "/api/interests",
                    Some(json!({ "name": name, "why": why })),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        let (_, body) = app
            .request(
                Method::POST,
                "/api/shared",
                Some(json!({ "url": "https://blog.example/kernels", "title": "Kernels" })),
            )
            .await;
        assert_eq!(
            body["item"]["interests"].as_array().unwrap().len(),
            2,
            "{body}"
        );
    }

    async fn fake_web() -> String {
        use axum::extract::Query;
        use axum::routing::get;
        use std::collections::HashMap;
        let app = axum::Router::new()
            .route(
                "/article",
                get(|| async {
                    axum::response::Html(
                        r#"<title>Kernels</title><meta name="description" content="A note on kernels.">
                        <article><p>Fused, they run <a href="/x">twice</a> as fast.</p></article>"#,
                    )
                }),
            )
            .route(
                "/paper.pdf",
                get(|| async { ([("content-type", "application/pdf")], "%PDF-1.7") }),
            )
            .route(
                "/oembed",
                get(|Query(q): Query<HashMap<String, String>>| async move {
                    assert_eq!(q["url"], "https://x.com/tri_dao/status/1234?s=20");
                    assert_eq!(q["omit_script"], "true");
                    axum::Json(json!({
                        "author_name": "Tri Dao",
                        "html": "<blockquote class=\"twitter-tweet\"><p lang=\"en\">FlashAttention 4 is out<br>Details soon</p>&mdash; Tri Dao</blockquote>",
                    }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    async fn share_url(app: &TestApp, body: Value) -> Value {
        let (status, body) = app.request(Method::POST, "/api/shared", Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    #[tokio::test]
    async fn kite_reads_a_shared_page_and_an_x_post() {
        let app = TestApp::new().await;
        let base = fake_web().await;

        // Pages on this machine aren't read until that's allowed.
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "http.private_addresses": false })),
        )
        .await;
        let body = share_url(&app, json!({ "url": format!("{base}/article") })).await;
        assert_eq!(
            body["page"]["message"], "it's on a private address",
            "{body}"
        );
        assert_eq!(body["item"]["title"], format!("{base}/article"));

        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({
                "http.private_addresses": true,
                "share.x_oembed_url": format!("{base}/oembed"),
            })),
        )
        .await;
        let body = share_url(&app, json!({ "url": format!("{base}/article#read") })).await;
        assert_eq!(body["page"]["message"], "kite already had it", "{body}");

        let body = share_url(&app, json!({ "url": format!("{base}/article?v=2") })).await;
        assert_eq!(body["page"]["ok"], true, "{body}");
        assert_eq!(body["item"]["title"], "Kernels");
        assert_eq!(
            body["item"]["text"],
            "A note on kernels.\n\nFused, they run twice as fast."
        );

        let body = share_url(&app, json!({ "url": format!("{base}/paper.pdf") })).await;
        assert_eq!(
            body["page"]["message"], "it's application/pdf, not a page",
            "{body}"
        );
        assert_eq!(body["item"]["title"], format!("{base}/paper.pdf"));

        let body = share_url(
            &app,
            json!({ "url": "https://x.com/tri_dao/status/1234?s=20" }),
        )
        .await;
        assert_eq!(body["page"]["ok"], true, "{body}");
        assert_eq!(body["item"]["title"], "FlashAttention 4 is out");
        assert_eq!(
            body["item"]["text"],
            "FlashAttention 4 is out\nDetails soon"
        );
        assert_eq!(body["item"]["author"], "Tri Dao");

        // A title you give is kept; the page fills in the text.
        let body = share_url(
            &app,
            json!({ "url": format!("{base}/article?v=3"), "title": "My name for it" }),
        )
        .await;
        assert_eq!(body["item"]["title"], "My name for it");
        assert!(
            body["item"]["text"]
                .as_str()
                .unwrap()
                .starts_with("A note on kernels.")
        );
    }
}
