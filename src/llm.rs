//! Talking to a model at any OpenAI-compatible endpoint: kite's own scorer
//! when `scoring.mode` is `endpoint`. Nothing here names a provider or a
//! model; both are settings.

use std::time::Duration;

use anyhow::{Context, bail};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::settings;

/// Where and how to reach the model.
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub url: String,
    pub key: String,
    pub model: String,
    pub timeout: Duration,
}

impl Endpoint {
    /// Reads the endpoint's settings; says what's missing if it isn't set up.
    pub fn load(c: &Connection) -> anyhow::Result<Self> {
        let url = settings::text(c, "scoring.endpoint_url")?;
        let model = settings::text(c, "scoring.model")?;
        if url.trim().is_empty() {
            bail!("set scoring.endpoint_url to an OpenAI-compatible API");
        }
        if model.trim().is_empty() {
            bail!("set scoring.model to the model the endpoint should use");
        }
        // Models can take a while; give them at least a minute.
        let timeout = settings::int(c, "http.timeout_seconds")?.max(60);
        Ok(Self {
            url: url.trim().trim_end_matches('/').to_owned(),
            key: settings::text(c, "scoring.endpoint_key")?,
            model: model.trim().to_owned(),
            timeout: Duration::from_secs(timeout as u64),
        })
    }

    /// Sends one chat and returns the model's answer parsed as a JSON
    /// object.
    pub async fn chat_json(
        &self,
        http: &reqwest::Client,
        system: &str,
        user: &str,
    ) -> anyhow::Result<Value> {
        let mut req = http
            .post(format!("{}/chat/completions", self.url))
            .timeout(self.timeout)
            .json(&json!({
                "model": self.model,
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user },
                ],
            }));
        if !self.key.is_empty() {
            req = req.bearer_auth(&self.key);
        }
        let res = req.send().await.map_err(|e| {
            anyhow::anyhow!("couldn't reach the endpoint: {}", crate::sources::short(&e))
        })?;
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        match status {
            200 => {}
            401 | 403 => {
                bail!("the endpoint refused the key ({status}): check scoring.endpoint_key")
            }
            404 => bail!("the endpoint has no /chat/completions: check scoring.endpoint_url"),
            429 => bail!("the endpoint is rate limiting kite (429); kite will try again later"),
            _ => bail!(
                "the endpoint answered {status}: {}",
                crate::feed::clip(&body, 300)
            ),
        }
        let answer: Value =
            serde_json::from_str(&body).context("the endpoint's answer wasn't JSON")?;
        let text = answer["choices"][0]["message"]["content"]
            .as_str()
            .context("the endpoint's answer had no message")?;
        object_in(text).context("the model's answer wasn't the JSON object kite asked for")
    }
}

/// The JSON object in a model's answer, even wrapped in a code fence or a
/// sentence.
pub fn object_in(text: &str) -> Option<Value> {
    if let Ok(v @ Value::Object(_)) = serde_json::from_str(text.trim()) {
        return Some(v);
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    match serde_json::from_str(text.get(start..=end)?) {
        Ok(v @ Value::Object(_)) => Some(v),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::post;
    use axum::{Json, Router};
    use std::sync::{Arc, Mutex};

    /// A stand-in endpoint that answers every chat with `answer(request)`,
    /// and keeps the requests.
    pub(crate) async fn fake_endpoint(
        answer: fn(&Value) -> String,
    ) -> (String, Arc<Mutex<Vec<Value>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |h: HeaderMap, Json(body): Json<Value>| async move {
                if h.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer k-1") {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                let content = answer(&body);
                kept.lock().unwrap().push(body);
                Json(json!({ "choices": [{ "message": { "role": "assistant", "content": content } }] }))
                    .into_response()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}/v1"), seen)
    }

    #[test]
    fn finds_the_object() {
        assert_eq!(object_in(r#"{"a":1}"#), Some(json!({"a": 1})));
        assert_eq!(
            object_in("```json\n{\"a\": [1]}\n```"),
            Some(json!({"a": [1]}))
        );
        assert_eq!(object_in("Here: {\"a\": 2}. Done."), Some(json!({"a": 2})));
        assert_eq!(object_in("[1, 2]"), None);
        assert_eq!(object_in("no"), None);
    }

    #[tokio::test]
    async fn chats_with_any_endpoint() {
        let (url, seen) = fake_endpoint(|_| "```json\n{\"ok\": true}\n```".into()).await;
        let mut e = Endpoint {
            url: url.clone(),
            key: "k-1".into(),
            model: "some-model".into(),
            timeout: Duration::from_secs(5),
        };
        let http = reqwest::Client::new();
        assert_eq!(
            e.chat_json(&http, "sys", "hi").await.unwrap(),
            json!({"ok": true})
        );
        let sent = seen.lock().unwrap()[0].clone();
        assert_eq!(sent["model"], "some-model");
        assert_eq!(sent["messages"][1]["content"], "hi");
        e.key = "wrong".into();
        let err = e
            .chat_json(&http, "sys", "hi")
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("check scoring.endpoint_key"), "{err}");
        assert!(!err.contains("wrong"), "the key never shows");
    }

    #[tokio::test]
    async fn says_what_is_missing() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let err = db
            .call(|c| Ok(Endpoint::load(c)))
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "set scoring.endpoint_url to an OpenAI-compatible API"
        );
    }
}
