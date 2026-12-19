//! Helpers for HTTP tests.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::routing::get;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use crate::AppState;
use crate::auth::{Auth, IdentityHeaders, Owner, PROXY_SECRET_HEADER, ProxySecrets};
use crate::db::Db;

/// The identity headers tests send, as a login proxy would set them.
pub fn headers() -> IdentityHeaders {
    IdentityHeaders::new("X-Auth-User", Some("X-Auth-Agent"), Some("X-Auth-Scope")).unwrap()
}

/// The owner every test speaks as.
pub const OWNER: &str = "Nikhil";

/// The proxy secret test servers expect.
pub const PROXY_SECRET: &str = "test-secret-0123456789abcdef0123456789abcdef";

pub struct TestApp {
    pub router: Router,
    db: Db,
    state: AppState,
}

/// A route behind the same login as the API, for testing the guards:
/// `GET` answers 200 and `POST` 201.
fn echo() -> Router<AppState> {
    Router::new().route(
        "/api/echo",
        get(|| async { StatusCode::OK }).post(|| async { StatusCode::CREATED }),
    )
}

impl TestApp {
    /// Every request is the user "dev".
    pub async fn new() -> Self {
        Self::build(Auth::Dev("dev".into())).await
    }

    /// Requests need the proxy's identity headers. Every request gets the
    /// proxy's secret, as Caddy adds it, unless the test sends its own.
    pub async fn with_proxy() -> Self {
        let mut app = Self::with_proxy_raw().await;
        app.router = app.router.layer(axum::middleware::map_request(
            |mut req: Request<Body>| async move {
                if !req.headers().contains_key(PROXY_SECRET_HEADER) {
                    req.headers_mut()
                        .insert(PROXY_SECRET_HEADER, PROXY_SECRET.parse().unwrap());
                }
                req
            },
        ));
        app
    }

    /// Like [`Self::with_proxy`], but nothing adds the proxy's secret.
    pub async fn with_proxy_raw() -> Self {
        let secrets = ProxySecrets::new(vec![PROXY_SECRET.into()]).unwrap();
        let owner = Owner::new(OWNER).unwrap();
        Self::build(Auth::Proxy {
            secrets,
            owner,
            headers: headers(),
        })
        .await
    }

    async fn build(auth: Auth) -> Self {
        Self::on(Db::open_in_memory().unwrap(), auth).await
    }

    /// A server on a given database, as after a restart.
    pub async fn on(db: Db, auth: Auth) -> Self {
        // Tests' fake sites listen on loopback.
        db.call(|c| {
            c.execute(
                "INSERT OR REPLACE INTO settings (key, value, updated_at)
                 VALUES ('http.private_addresses', 'true', 0)",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let state = AppState::new(db.clone());
        Self {
            router: crate::build(state.clone(), auth, echo()),
            db,
            state,
        }
    }

    pub async fn request(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.request_with(method, uri, body, &[]).await
    }

    pub async fn request_with(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()))
        };
        (status, value)
    }

    /// The server's state, for running background work by hand.
    pub fn state(&self) -> AppState {
        self.state.clone()
    }

    /// Runs `f` on the test server's database, as kite's own code would.
    pub async fn state_db<F>(&self, f: F)
    where
        F: FnOnce(&mut rusqlite::Connection) + Send + 'static,
    {
        self.db
            .call(move |c| {
                f(c);
                Ok(())
            })
            .await
            .unwrap();
    }

    pub async fn get(&self, uri: &str) -> (StatusCode, Value) {
        self.request(Method::GET, uri, None).await
    }
}
