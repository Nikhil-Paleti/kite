//! kite server library: the HTTP app and everything behind it.

pub mod auth;
pub mod canon;
pub mod db;
pub mod error;
pub mod feed;
pub mod feed_api;
pub mod hf;
pub mod hn;
pub mod ideas;
pub mod ideas_job;
pub mod items;
pub mod llm;
pub mod mcp;
pub mod quota;
pub mod same_site;
pub mod scorer;
pub mod settings;
pub mod slate;
pub mod sources;
#[cfg(test)]
pub(crate) mod testutil;
pub mod watch;
pub mod youtube;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use serde_json::json;

use crate::db::Db;
use crate::error::ApiError;

/// What every handler can reach. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    /// For calls to other sites (slate, feeds). Each call sets its own
    /// timeout from the `http.timeout_seconds` setting.
    pub http: reqwest::Client,
    /// Wakes the source scheduler when sources change.
    pub wake: std::sync::Arc<tokio::sync::Notify>,
}

impl AppState {
    pub fn new(db: Db) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("kite/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("an HTTP client with no special settings builds");
        Self {
            db,
            http,
            wake: Default::default(),
        }
    }
}

/// Now, in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Builds the HTTP router. Every request but `/healthz` needs the proxy's
/// secret, and everything under `/api` also needs a caller (see [`auth`]).
/// Writes must come from kite's own pages or from programs that aren't
/// browsers (see [`same_site`]).
pub fn app(state: AppState, auth: auth::Auth) -> Router {
    build(state, auth, Router::new())
}

/// [`app`], with `extra` routes behind the same login as `/api`. Tests use
/// it to reach the guards before kite has routes of its own to test them on.
pub(crate) fn build(state: AppState, auth: auth::Auth, extra: Router<AppState>) -> Router {
    let api = Router::new()
        .route("/api/me", get(auth::me))
        .merge(settings::routes())
        .merge(slate::routes())
        .merge(watch::routes())
        .merge(sources::routes())
        .merge(mcp::routes())
        .merge(ideas::routes())
        .merge(scorer::routes())
        .merge(ideas_job::routes())
        .merge(feed_api::routes())
        .merge(extra)
        .route_layer(axum::middleware::from_fn_with_state(
            auth.clone(),
            auth::identify,
        ));
    Router::new()
        .route("/healthz", get(healthz))
        .merge(api)
        .fallback(not_found)
        .with_state(state)
        .layer(axum::middleware::from_fn(same_site::guard))
        .layer(axum::middleware::from_fn_with_state(auth, auth::proxy_gate))
        .layer(axum::middleware::from_fn(locked_down))
}

/// Whether kite is up and its database answers. It needs no login, so it
/// says nothing else: not the version, not the schema (both are in the
/// startup log).
async fn healthz(State(state): State<AppState>) -> Response {
    match state.db.call(|c| Ok(db::schema_version(c)?)).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false })),
        )
            .into_response(),
    }
}

async fn not_found() -> ApiError {
    ApiError::NotFound("no such page".into())
}

/// Headers every answer gets, refusals from the proxy gate included. Data
/// (`/api`, `/mcp`, `/healthz`) and any answer without cache rules of its own
/// is never kept by a browser or a cache in between, so signing out leaves
/// none of it behind. Everything else may load and run nothing.
async fn locked_down(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let data = path == "/api" || path.starts_with("/api/") || path == "/mcp" || path == "/healthz";
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    if data {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    } else {
        h.entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    h.entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(
            "default-src 'none'; frame-ancestors 'none'",
        ));
    h.entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
    h.entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static("no-referrer"));
    h.entry(header::X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("DENY"));
    res
}

#[cfg(test)]
mod tests {
    use crate::testutil::TestApp;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn healthz_says_only_ok() {
        let (status, body) = TestApp::new().await.get("/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, serde_json::json!({"ok": true}));
    }

    #[tokio::test]
    async fn unknown_paths_are_json_404s() {
        let (status, body) = TestApp::new().await.get("/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "not_found");
    }

    #[tokio::test]
    async fn every_answer_is_locked_down_and_never_cached() {
        let app = TestApp::new().await;
        for path in ["/api/me", "/api/nope", "/healthz", "/", "/mcp"] {
            let req = Request::get(path).body(Body::empty()).unwrap();
            let res = app.router.clone().oneshot(req).await.unwrap();
            let h = res.headers();
            assert_eq!(h["cache-control"], "no-store", "{path}");
            assert_eq!(h["x-content-type-options"], "nosniff", "{path}");
            assert_eq!(h["referrer-policy"], "no-referrer", "{path}");
            assert_eq!(h["x-frame-options"], "DENY", "{path}");
            assert_eq!(
                h["content-security-policy"], "default-src 'none'; frame-ancestors 'none'",
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn refusals_without_the_proxy_secret_are_locked_down_too() {
        let app = TestApp::with_proxy_raw().await;
        for path in ["/", "/api/me"] {
            let req = Request::get(path).body(Body::empty()).unwrap();
            let res = app.router.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
            let h = res.headers();
            assert_eq!(h["cache-control"], "no-store", "{path}");
            assert_eq!(h["x-frame-options"], "DENY", "{path}");
        }
    }
}
