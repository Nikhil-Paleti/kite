//! Hacker News, through its Algolia search API: the front page, and a
//! search per interest for its watch terms.

use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::feed::{clip, plain};
use crate::items::Found;
use crate::{AppState, settings};

#[derive(Deserialize)]
struct Page {
    hits: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    #[serde(rename = "objectID")]
    id: String,
    title: Option<String>,
    url: Option<String>,
    author: Option<String>,
    points: Option<i64>,
    created_at_i: Option<i64>,
    story_text: Option<String>,
}

fn found(h: Hit, max_text: usize) -> Option<Found> {
    let comments = format!("https://news.ycombinator.com/item?id={}", h.id);
    Some(Found {
        link: h
            .url
            .filter(|u| u.starts_with("http"))
            .unwrap_or_else(|| comments.clone()),
        title: h.title.filter(|t| !t.trim().is_empty())?,
        text: clip(
            &plain(h.story_text.as_deref().unwrap_or_default()),
            max_text,
        ),
        author: h.author.unwrap_or_default(),
        points: Some(h.points.unwrap_or_default()),
        comments_url: comments,
        published_at: h.created_at_i.map(|t| t * 1000),
        ..Found::default()
    })
}

struct Ask {
    base: String,
    per_search: i64,
    days: i64,
    max_text: usize,
}

async fn ask(state: &AppState) -> anyhow::Result<Ask> {
    state
        .db
        .call(|c| {
            Ok(Ask {
                base: settings::text(c, "hn.api_url")?,
                per_search: settings::int(c, "hn.results_per_search")?,
                days: settings::int(c, "hn.search_days")?,
                max_text: settings::int(c, "items.text_chars")?.max(0) as usize,
            })
        })
        .await
}

async fn get(state: &AppState, url: url::Url, timeout: Duration) -> anyhow::Result<Vec<Hit>> {
    let body = crate::sources::get_text(state, url.as_str(), timeout).await?;
    let page: Page =
        serde_json::from_str(&body).context("Hacker News sent something kite can't read")?;
    Ok(page.hits)
}

fn endpoint(base: &str, path: &str) -> anyhow::Result<url::Url> {
    anyhow::ensure!(!base.is_empty(), "set hn.api_url to read Hacker News");
    url::Url::parse(&format!("{}/{path}", base.trim_end_matches('/')))
        .context("hn.api_url isn't a web address")
}

/// The stories on the front page now.
pub async fn front(state: &AppState, timeout: Duration) -> anyhow::Result<Vec<Found>> {
    let a = ask(state).await?;
    let mut url = endpoint(&a.base, "search")?;
    url.query_pairs_mut()
        .append_pair("tags", "front_page")
        .append_pair("hitsPerPage", &a.per_search.to_string());
    Ok(get(state, url, timeout)
        .await?
        .into_iter()
        .filter_map(|h| found(h, a.max_text))
        .collect())
}

/// Stories that match each of `queries`, one search each: from the last
/// `hn.search_days` the first time, then only those posted since that
/// search last ran. Returns them with when each search ran, in `cursor`'s
/// shape.
pub async fn search(
    state: &AppState,
    queries: &[String],
    timeout: Duration,
    cursor: &Value,
) -> anyhow::Result<(Vec<Found>, Value)> {
    let a = ask(state).await?;
    let now = crate::now_ms() / 1000;
    let window = now - a.days.max(1) * 86_400;
    let mut out = Vec::new();
    let mut searched = Map::new();
    for q in queries {
        let since = cursor["searched"][q].as_i64().unwrap_or(0).max(window);
        let mut url = endpoint(&a.base, "search")?;
        url.query_pairs_mut()
            .append_pair("query", q)
            .append_pair("tags", "story")
            .append_pair("numericFilters", &format!("created_at_i>{since}"))
            .append_pair("hitsPerPage", &a.per_search.to_string());
        out.extend(
            get(state, url, timeout)
                .await
                .with_context(|| format!("searching for {q:?}"))?
                .into_iter()
                .filter_map(|h| found(h, a.max_text)),
        );
        searched.insert(q.clone(), json!(now));
    }
    Ok((out, json!({ "searched": searched })))
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::extract::Query;
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use std::collections::HashMap;

    async fn fake_hn() -> String {
        let app = axum::Router::new().route(
            "/api/v1/search",
            axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
                let hits = if q.get("tags").map(String::as_str) == Some("front_page") {
                    json!([
                        { "objectID": "1", "title": "Show HN: a thing", "url": "https://thing.example/",
                          "author": "pg", "points": 300, "created_at_i": 1_796_000_000 },
                        { "objectID": "2", "title": "Ask HN: what now?", "url": null,
                          "story_text": "<p>Asking &amp; wondering</p>", "points": 5 },
                    ])
                } else {
                    assert!(q["numericFilters"].starts_with("created_at_i>"));
                    let term = q["query"].clone();
                    json!([{ "objectID": format!("s-{term}"), "title": format!("All about {term}"),
                             "url": format!("https://news.example/{term}"), "points": 40 }])
                };
                axum::Json(json!({ "hits": hits }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    async fn run(app: &TestApp, kind: &str, config: Value, interests: Value) -> Value {
        let (status, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": kind, "config": config, "interests": interests })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        let (_, body) = app
            .request(Method::POST, &format!("/api/sources/{}/run", s["id"]), None)
            .await;
        body
    }

    #[tokio::test]
    async fn front_page_and_searches() {
        let app = TestApp::new().await;
        let base = fake_hn().await;
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "hn.api_url": base, "noise.hn_min_points": 10 })),
        )
        .await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name) VALUES
                    ('rust', 'Rust'), ('gpu', 'GPU kernels')",
            )
            .unwrap();
        })
        .await;

        let body = run(&app, "hn_front", json!({}), json!([])).await;
        assert_eq!(
            body["last"]["message"], "1 new, 0 already seen, 1 filtered out",
            "{body}"
        );

        let body = run(
            &app,
            "hn_search",
            json!({ "queries": "CUDA\ntriton\n" }),
            json!(["gpu"]),
        )
        .await;
        assert_eq!(body["last"]["message"], "2 new, 0 already seen", "{body}");
        let body = run(
            &app,
            "hn_search",
            json!({ "queries": ["Rust", "CUDA"] }),
            json!([]),
        )
        .await;
        assert_eq!(body["last"]["message"], "1 new, 1 already seen", "{body}");

        let rows: Vec<(String, String, i64)> = app
            .state()
            .db
            .call(|c| {
                Ok(c.prepare(
                    "SELECT i.title, ii.interest_id, i.points FROM items i
                     JOIN item_interests ii ON ii.item_id = i.id ORDER BY i.title, ii.interest_id",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?)
            })
            .await
            .unwrap();
        assert_eq!(
            rows,
            [
                ("All about CUDA".into(), "gpu".into(), 40),
                ("All about CUDA".into(), "rust".into(), 40),
                ("All about Rust".into(), "gpu".into(), 40),
                ("All about Rust".into(), "rust".into(), 40),
                ("All about triton".into(), "gpu".into(), 40),
                ("Show HN: a thing".into(), "gpu".into(), 300),
                ("Show HN: a thing".into(), "rust".into(), 300),
            ]
        );
    }
}
