//! Hugging Face daily papers: the research papers people picked that day.

use std::time::Duration;

use anyhow::Context;
use serde_json::Value;

use crate::feed::clip;
use crate::items::Found;
use crate::{AppState, settings};

fn paper(v: &Value, max_text: usize) -> Option<Found> {
    let p = &v["paper"];
    let id = p["id"].as_str().filter(|s| !s.is_empty())?;
    let pick = |k: &str| {
        p[k].as_str()
            .or_else(|| v[k].as_str())
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let title = pick("title");
    if title.is_empty() {
        return None;
    }
    let authors: Vec<&str> = p["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["name"].as_str())
        .collect();
    let published = p["publishedAt"]
        .as_str()
        .or_else(|| v["publishedAt"].as_str())
        .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
        .map(|d| d.timestamp_millis());
    Some(Found {
        link: format!("https://huggingface.co/papers/{id}"),
        title,
        text: clip(&pick("summary"), max_text),
        author: authors.join(", "),
        thumbnail: v["thumbnail"].as_str().unwrap_or_default().to_owned(),
        published_at: published,
        ..Found::default()
    })
}

/// Today's daily papers, as many as `hf.papers_per_day`, unless the list
/// hasn't changed since `cursor`: `None` then. Returns what to send next
/// time with the papers.
pub async fn daily(
    state: &AppState,
    timeout: Duration,
    cursor: &Value,
) -> anyhow::Result<Option<(Vec<Found>, Value)>> {
    let (base, limit, max_text) = state
        .db
        .call(|c| {
            Ok((
                settings::text(c, "hf.api_url")?,
                settings::int(c, "hf.papers_per_day")?,
                settings::int(c, "items.text_chars")?.max(0) as usize,
            ))
        })
        .await?;
    anyhow::ensure!(
        !base.is_empty(),
        "set hf.api_url to read Hugging Face papers"
    );
    let mut url = url::Url::parse(&format!("{}/daily_papers", base.trim_end_matches('/')))
        .context("hf.api_url isn't a web address")?;
    url.query_pairs_mut()
        .append_pair("limit", &limit.to_string());
    let Some((body, next)) =
        crate::sources::get_changed(state, url.as_str(), timeout, cursor).await?
    else {
        return Ok(None);
    };
    let list: Vec<Value> =
        serde_json::from_str(&body).context("Hugging Face sent something kite can't read")?;
    Ok(Some((
        list.iter().filter_map(|v| paper(v, max_text)).collect(),
        next,
    )))
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    #[tokio::test]
    async fn daily_papers_fold_into_arxiv() {
        let fake = axum::Router::new().route(
            "/api/daily_papers",
            axum::routing::get(|| async {
                axum::Json(json!([
                    { "paper": { "id": "2412.00001", "title": "Speculative\n decoding, faster",
                                 "summary": "We make it faster.", "authors": [{ "name": "A" }, { "name": "B" }],
                                 "publishedAt": "2026-12-01T00:00:00.000Z", "upvotes": 12 },
                      "thumbnail": "https://cdn.example/t.png" },
                    { "paper": { "id": "2412.00002" }, "title": "Title only at the top" },
                    { "paper": {}, "title": "No id" },
                ]))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/api", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

        let app = TestApp::new().await;
        app.request(
            Method::PATCH,
            "/api/settings",
            Some(json!({ "hf.api_url": base })),
        )
        .await;
        // The same paper from an arXiv feed first: Hugging Face's copy merges into it.
        app.state_db(|c| {
            crate::items::store(
                c,
                &crate::items::From {
                    source_id: None,
                    kind: "rss",
                    interests: &[],
                    only_matching: false,
                },
                vec![crate::items::tests::found(
                    "https://arxiv.org/abs/2412.00001v1",
                    "Speculative decoding, faster",
                )],
                &crate::items::Rules::default(),
                0,
            )
            .unwrap();
        })
        .await;
        let (status, s) = app
            .request(
                Method::POST,
                "/api/sources",
                Some(json!({ "kind": "hf_papers" })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        let (_, body) = app
            .request(Method::POST, &format!("/api/sources/{}/run", s["id"]), None)
            .await;
        assert_eq!(body["last"]["message"], "1 new, 1 already seen", "{body}");
        let (title, thumb): (String, String) = app
            .state()
            .db
            .call(|c| {
                Ok(c.query_row(
                    "SELECT title, thumbnail FROM items WHERE url = 'https://arxiv.org/abs/2412.00001'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .await
            .unwrap();
        assert_eq!(
            (title.as_str(), thumb.as_str()),
            ("Speculative decoding, faster", "https://cdn.example/t.png")
        );
    }
}
