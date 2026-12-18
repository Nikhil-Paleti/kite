//! YouTube search through the YouTube Data API: recent videos that match a
//! source's searches. Each search is one call, and kite never
//! makes more than `youtube.daily_calls` in a day (UTC), so the API key's
//! quota lasts. Channel uploads come through `rss` sources instead, which
//! cost nothing.

use std::time::Duration;

use anyhow::{Context, bail};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::feed::{clip, plain};
use crate::items::Found;
use crate::quota::utc_now;
use crate::{AppState, settings};

const API: &str = "youtube";

/// Takes one call from today's allowance, or says there's none left.
pub fn take_call(c: &Connection, cap: i64) -> rusqlite::Result<bool> {
    Ok(crate::quota::take(c, API, 1, cap)? == 1)
}

/// Today's calls so far.
pub fn calls_today(c: &Connection) -> rusqlite::Result<i64> {
    crate::quota::used(c, API)
}

fn video(v: &Value, max_text: usize) -> Option<Found> {
    let id = v["id"]["videoId"].as_str()?;
    let s = &v["snippet"];
    let thumbs = &s["thumbnails"];
    Some(Found {
        link: format!("https://www.youtube.com/watch?v={id}"),
        title: plain(s["title"].as_str()?),
        text: clip(
            &plain(s["description"].as_str().unwrap_or_default()),
            max_text,
        ),
        author: plain(s["channelTitle"].as_str().unwrap_or_default()),
        thumbnail: ["high", "medium", "default"]
            .iter()
            .find_map(|k| thumbs[*k]["url"].as_str())
            .unwrap_or_default()
            .to_owned(),
        published_at: s["publishedAt"]
            .as_str()
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.timestamp_millis()),
        ..Found::default()
    })
}

/// Searches videos for each of `queries`, one call each, until today's
/// allowance runs out: from the last `youtube.search_days` the first time,
/// then only those published since that search last ran. Returns them with
/// when each search ran, in `cursor`'s shape.
pub async fn search(
    state: &AppState,
    queries: &[String],
    timeout: Duration,
    cursor: &Value,
) -> anyhow::Result<(Vec<Found>, Value)> {
    let (base, key, cap, per, days, max_text) = state
        .db
        .call(|c| {
            Ok((
                settings::text(c, "youtube.api_url")?,
                settings::text(c, "youtube.api_key")?,
                settings::int(c, "youtube.daily_calls")?,
                settings::int(c, "youtube.results_per_search")?,
                settings::int(c, "youtube.search_days")?,
                settings::int(c, "items.text_chars")?.max(0) as usize,
            ))
        })
        .await?;
    if key.is_empty() {
        bail!("set youtube.api_key, a YouTube Data API key, to search YouTube");
    }
    if base.is_empty() {
        bail!("set youtube.api_url to search YouTube");
    }
    let now = utc_now();
    let window = (now - chrono::Duration::days(days.max(1))).timestamp();
    let terms = queries;
    let mut out = Vec::new();
    let mut searched = 0;
    // A search that didn't run keeps when it last did.
    let mut ran: Map<String, Value> = cursor["searched"].as_object().cloned().unwrap_or_default();
    ran.retain(|q, _| terms.contains(q));
    for term in terms {
        if !state.db.call(move |c| Ok(take_call(c, cap)?)).await? {
            break;
        }
        searched += 1;
        let since = ran
            .get(term)
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(window);
        let after = chrono::DateTime::from_timestamp(since, 0)
            .unwrap_or(now)
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let mut url = url::Url::parse(&format!("{}/search", base.trim_end_matches('/')))
            .context("youtube.api_url isn't a web address")?;
        url.query_pairs_mut()
            .append_pair("part", "snippet")
            .append_pair("type", "video")
            .append_pair("q", term)
            .append_pair("maxResults", &per.to_string())
            .append_pair("publishedAfter", &after)
            .append_pair("key", &key);
        // Errors never include the address: it holds the API key.
        let res = state
            .http
            .get(url)
            .timeout(timeout)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    anyhow::anyhow!("YouTube took too long")
                } else {
                    anyhow::anyhow!("couldn't reach YouTube")
                }
            })?;
        let status = res.status();
        if !status.is_success() {
            bail!("YouTube answered {status} searching for {term:?}");
        }
        let body: Value = res
            .json()
            .await
            .map_err(|_| anyhow::anyhow!("YouTube sent something kite can't read"))?;
        out.extend(
            body["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| video(v, max_text)),
        );
        ran.insert(term.clone(), json!(now.timestamp()));
    }
    if searched == 0 && !terms.is_empty() {
        bail!("today's {cap} YouTube searches (youtube.daily_calls) are used up");
    }
    if searched < terms.len() {
        tracing::info!(
            searched,
            of = terms.len(),
            "YouTube allowance ran out partway"
        );
    }
    Ok((out, json!({ "searched": ran })))
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::extract::Query;
    use axum::http::{Method, StatusCode};
    use serde_json::json;
    use std::collections::HashMap;

    #[tokio::test]
    async fn searches_stop_at_the_daily_cap() {
        let fake = axum::Router::new().route(
            "/youtube/v3/search",
            axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q["key"], "k-123");
                assert_eq!(q["type"], "video");
                let term = &q["q"];
                axum::Json(json!({ "items": [
                    { "id": { "videoId": format!("v-{term}") },
                      "snippet": { "title": format!("Learning {term} &amp; more"), "description": "d",
                                   "channelTitle": "Chan", "publishedAt": "2026-12-01T00:00:00Z",
                                   "thumbnails": { "medium": { "url": "https://i.ytimg.com/m.jpg" } } } },
                    { "id": { "kind": "youtube#channel" }, "snippet": { "title": "a channel" } },
                ]}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/youtube/v3", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch("INSERT INTO interests (id, name) VALUES ('gpu', 'GPU')")
                .unwrap();
        })
        .await;
        let (status, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "youtube_search",
                             "config": { "queries": ["CUDA", "triton", "cutlass"] } })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        let run = format!("/api/sources/{}/run", s["id"]);

        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["ok"], false);
        assert!(
            body["last"]["message"]
                .as_str()
                .unwrap()
                .contains("youtube.api_key")
        );

        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "youtube.api_url": base, "youtube.api_key": "k-123", "youtube.daily_calls": 2 })),
        )
        .await;
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["message"], "2 new, 0 already seen", "{body}");
        let (_, body) = app.request(Method::POST, &run, None).await;
        assert_eq!(body["last"]["ok"], false);
        let message = body["last"]["message"].as_str().unwrap();
        assert!(message.contains("used up"), "{message}");
        assert!(!message.contains("k-123"));

        let title: String = app
            .state()
            .db
            .call(|c| {
                Ok(
                    c.query_row("SELECT title FROM items ORDER BY id LIMIT 1", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .await
            .unwrap();
        assert_eq!(title, "Learning CUDA & more");
    }
}
