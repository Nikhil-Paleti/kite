//! Who is calling. kite has no login of its own: a proxy in front of it
//! (Caddy with `forward_auth`, or anything like it) signs people in and
//! passes on who is calling in headers, after dropping any the client sent.
//! Which headers is a setting ([`IdentityHeaders`]), so any login system
//! that can set a header works. deploy/ has one example setup.
//!
//! Those headers only mean something if they came from the proxy, so the
//! proxy also sends a shared secret in `X-Kite-Proxy-Secret`. Every request
//! but `/healthz` needs it, the web app's files included; anything else that
//! can reach kite's port (another program on the machine, a web page using
//! DNS rebinding) is refused before kite looks at who it says it is.
//!
//! kite is for one person. `KITE_OWNER` names them, as the proxy names
//! users; anyone else the proxy lets in is refused.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, ensure};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;

/// The header the proxy proves itself with.
pub const PROXY_SECRET_HEADER: &str = "x-kite-proxy-secret";

/// How the API learns who is calling.
#[derive(Clone, Debug)]
pub enum Auth {
    /// Trust the identity headers on requests that carry the proxy's
    /// secret, and let in only the owner. Anything else is refused.
    Proxy {
        secrets: ProxySecrets,
        owner: Owner,
        headers: IdentityHeaders,
    },
    /// Local development: every request is this user, no headers needed.
    /// Debug builds only, so a release binary can't run without login.
    #[cfg(any(debug_assertions, test))]
    Dev(String),
}

/// Which request headers carry who is calling. The proxy must set them and
/// drop any the client sent; kite refuses a request that has one twice.
#[derive(Clone, Debug)]
pub struct IdentityHeaders {
    /// The signed-in person, matched against the owner.
    pub user: HeaderName,
    /// The token's or app's name when an agent is calling. Absent, empty or
    /// `-` means a person in the browser. Unset: every caller is a person.
    pub agent: Option<HeaderName>,
    /// `read` or `read-write`. Unset: every caller may write. Set but
    /// missing (or anything else) on a request: read only.
    pub scope: Option<HeaderName>,
}

impl IdentityHeaders {
    /// The usual header for the signed-in user (Authelia, Authentik,
    /// oauth2-proxy and others can send it).
    pub const DEFAULT_USER: &str = "Remote-User";

    pub fn new(user: &str, agent: Option<&str>, scope: Option<&str>) -> anyhow::Result<Self> {
        let name = |n: &str| {
            HeaderName::from_bytes(n.trim().as_bytes())
                .with_context(|| format!("{n:?} is not a header name"))
        };
        let opt = |n: Option<&str>| n.filter(|n| !n.trim().is_empty()).map(name).transpose();
        let h = IdentityHeaders {
            user: name(user)?,
            agent: opt(agent)?,
            scope: opt(scope)?,
        };
        let mut all = h.names().map(HeaderName::as_str).collect::<Vec<_>>();
        ensure!(
            !all.contains(&PROXY_SECRET_HEADER),
            "{PROXY_SECRET_HEADER} carries the proxy's secret, not who is calling"
        );
        all.sort_unstable();
        let n = all.len();
        all.dedup();
        ensure!(all.len() == n, "the identity headers must all differ");
        Ok(h)
    }

    fn names(&self) -> impl Iterator<Item = &HeaderName> {
        std::iter::once(&self.user)
            .chain(&self.agent)
            .chain(&self.scope)
    }

    /// The caller these headers describe, or `None` when there's no user or
    /// any of them was sent twice.
    fn caller(&self, h: &HeaderMap) -> Option<Caller> {
        if self.names().any(|n| h.get_all(n).iter().count() > 1) {
            return None;
        }
        let get = |name: &HeaderName| {
            h.get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let agent = self.agent.as_ref().and_then(get).filter(|a| a != "-");
        let scope = match &self.scope {
            None => "read-write".to_owned(),
            Some(n) => match get(n).as_deref() {
                Some("read-write") => "read-write".to_owned(),
                _ => "read".to_owned(),
            },
        };
        Some(Caller {
            user: get(&self.user)?,
            via: if agent.is_some() { "token" } else { "session" }.into(),
            token: agent.unwrap_or_else(|| "-".into()),
            scope,
        })
    }
}

/// The one user kite serves, exactly as the proxy names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner(Arc<str>);

impl Owner {
    pub fn new(name: &str) -> anyhow::Result<Self> {
        let name = name.trim();
        ensure!(!name.is_empty(), "KITE_OWNER is empty");
        Ok(Owner(name.into()))
    }

    fn is(&self, user: &str) -> bool {
        *self.0 == *user
    }
}

/// The secrets the proxy may send: the current one and, while you rotate it,
/// the next. Never printed, logged or sent back.
#[derive(Clone)]
pub struct ProxySecrets(Arc<Vec<Vec<u8>>>);

impl std::fmt::Debug for ProxySecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ProxySecrets({} hidden)", self.0.len())
    }
}

impl ProxySecrets {
    /// Shortest secret kite takes: 32 bytes, like `openssl rand -hex 32`
    /// (which gives 64 characters).
    pub const MIN_LEN: usize = 32;

    /// One or two secrets, each at least [`Self::MIN_LEN`] bytes of
    /// printable ASCII (they travel in a header).
    pub fn new(secrets: Vec<String>) -> anyhow::Result<Self> {
        ensure!(
            matches!(secrets.len(), 1 | 2),
            "give one proxy secret, or two while you rotate (got {})",
            secrets.len()
        );
        for s in &secrets {
            ensure!(
                s.len() >= Self::MIN_LEN,
                "a proxy secret must be at least {} bytes; make one with `openssl rand -hex 32`",
                Self::MIN_LEN
            );
            ensure!(
                s.bytes().all(|b| b.is_ascii_graphic()),
                "a proxy secret may only hold printable ASCII with no spaces"
            );
        }
        Ok(Self(Arc::new(
            secrets.into_iter().map(String::into_bytes).collect(),
        )))
    }

    /// Reads the secret file: one secret per line (two while you rotate),
    /// blank lines ignored. On Unix the file must not be readable by group
    /// or others, except that systemd's credentials directory
    /// (`$CREDENTIALS_DIRECTORY`, from `LoadCredential=`) may hand it over
    /// group-readable: only the service can reach that directory.
    pub fn from_file(path: &Path) -> anyhow::Result<Self> {
        let creds = std::env::var_os("CREDENTIALS_DIRECTORY").map(std::path::PathBuf::from);
        Self::from_file_in(path, creds.as_deref())
    }

    /// [`Self::from_file`], with systemd's credentials directory passed in.
    fn from_file_in(path: &Path, credentials: Option<&Path>) -> anyhow::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path)
                .with_context(|| format!("reading {}", path.display()))?
                .permissions()
                .mode();
            let in_credentials = credentials.is_some_and(|dir| {
                match (std::fs::canonicalize(dir), std::fs::canonicalize(path)) {
                    (Ok(dir), Ok(file)) => file.parent() == Some(dir.as_path()),
                    _ => false,
                }
            });
            let private = if in_credentials { 0o007 } else { 0o077 };
            if mode & private != 0 {
                anyhow::bail!(
                    "{} is readable by others (mode {:o}); run `chmod 600` on it",
                    path.display(),
                    mode & 0o777
                );
            }
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let secrets = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        Self::new(secrets).with_context(|| format!("in {}", path.display()))
    }

    /// Whether `given` is one of the secrets. Every secret is compared, in
    /// time that doesn't depend on where the bytes differ.
    fn matches(&self, given: &[u8]) -> bool {
        self.0
            .iter()
            .fold(false, |found, s| found | constant_time_eq(s, given))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// Refuses every request that didn't come through the proxy, before routing,
/// and drops the secret so nothing after this sees it. `/healthz` stays open
/// so a deploy can check kite is up; it says nothing about the data.
pub async fn proxy_gate(State(auth): State<Auth>, mut req: Request, next: Next) -> Response {
    let secrets = match &auth {
        Auth::Proxy { secrets, .. } => secrets,
        #[cfg(any(debug_assertions, test))]
        Auth::Dev(_) => return next.run(req).await,
    };
    let mut sent = req.headers().get_all(PROXY_SECRET_HEADER).iter();
    let ok = match (sent.next(), sent.next()) {
        (Some(secret), None) => secrets.matches(secret.as_bytes()),
        _ => false,
    };
    req.headers_mut().remove(PROXY_SECRET_HEADER);
    if ok || req.uri().path() == "/healthz" {
        next.run(req).await
    } else {
        ApiError::Unauthorized.into_response()
    }
}

/// The caller, as the proxy described them. `GET /api/me` sends this back.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Caller {
    /// The person.
    pub user: String,
    /// `session` for a person, `token` for an agent, `dev` in dev mode.
    pub via: String,
    /// The agent's token or app name, `-` for a person.
    pub token: String,
    /// `read` or `read-write`.
    pub scope: String,
}

impl Caller {
    /// The agent's name when an agent is calling, `None` for a person.
    pub fn agent(&self) -> Option<&str> {
        (self.via == "token").then_some(self.token.as_str())
    }

    pub fn can_write(&self) -> bool {
        self.scope == "read-write"
    }
}

/// Finds the caller, refuses requests without one, and refuses writes from
/// read-only tokens (a proxy may check that too; this is the second lock).
pub async fn identify(State(auth): State<Auth>, mut req: Request, next: Next) -> Response {
    let caller = match &auth {
        #[cfg(any(debug_assertions, test))]
        Auth::Dev(user) => Caller {
            user: user.clone(),
            via: "dev".into(),
            token: "-".into(),
            scope: "read-write".into(),
        },
        Auth::Proxy { owner, headers, .. } => match headers.caller(req.headers()) {
            Some(c) if owner.is(&c.user) => c,
            Some(_) => {
                return ApiError::Forbidden("this kite belongs to someone else".into())
                    .into_response();
            }
            None => return ApiError::Unauthorized.into_response(),
        },
    };
    // MCP sends reads as POSTs too; it refuses read-only tokens per tool.
    let reads_only = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        || req.uri().path() == "/mcp";
    if !reads_only && !caller.can_write() {
        return ApiError::Forbidden("this token is read-only".into()).into_response();
    }
    req.extensions_mut().insert(caller);
    next.run(req).await
}

/// `GET /api/me`: who kite thinks is calling, so the CLI can check a
/// token and say which one it is.
pub async fn me(caller: Caller) -> axum::Json<Caller> {
    axum::Json(caller)
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Caller>()
            .cloned()
            .ok_or(ApiError::Unauthorized)
    }
}

#[cfg(test)]
mod tests {
    use crate::testutil::{PROXY_SECRET, TestApp};
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    async fn status(
        app: &TestApp,
        method: Method,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> StatusCode {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = req
            .header("content-type", "application/json")
            .body(Body::from(r#"{"hello":"kite"}"#))
            .unwrap();
        app.router.clone().oneshot(req).await.unwrap().status()
    }

    const ME: [(&str, &str); 4] = [
        ("x-auth-user", "Nikhil"),
        ("x-auth-via", "session"),
        ("x-auth-agent", "-"),
        ("x-auth-scope", "read-write"),
    ];

    #[tokio::test]
    async fn proxy_headers_guard_the_api_but_not_healthz() {
        let app = TestApp::with_proxy().await;
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &[]).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &[("x-auth-user", "Nikhil")]).await,
            StatusCode::OK,
            "a person, no agent, read only"
        );
        assert_eq!(
            status(
                &app,
                Method::GET,
                "/api/echo",
                &[("x-auth-user", ""), ("x-auth-via", "session")]
            )
            .await,
            StatusCode::UNAUTHORIZED,
            "empty user"
        );
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &ME).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, Method::POST, "/api/echo", &ME).await,
            StatusCode::CREATED
        );
        assert_eq!(
            status(&app, Method::GET, "/healthz", &[]).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn read_tokens_cannot_write() {
        let app = TestApp::with_proxy().await;
        let read = [
            ("x-auth-user", "Nikhil"),
            ("x-auth-via", "token"),
            ("x-auth-agent", "n8n"),
            ("x-auth-scope", "read"),
        ];
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &read).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, Method::POST, "/api/echo", &read).await,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn me_says_who_is_calling() {
        let app = TestApp::with_proxy().await;
        let token = [
            ("x-auth-user", "Nikhil"),
            ("x-auth-via", "token"),
            ("x-auth-agent", "mac-cli"),
            ("x-auth-scope", "read-write"),
        ];
        let (status, body) = app.request_with(Method::GET, "/api/me", None, &token).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            serde_json::json!({"user": "Nikhil", "via": "token", "token": "mac-cli", "scope": "read-write"})
        );
        let (status, _) = app.request_with(Method::GET, "/api/me", None, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn dev_mode_needs_no_headers() {
        let app = TestApp::new().await;
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &[]).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn every_request_but_healthz_needs_the_proxy_secret() {
        let app = TestApp::with_proxy_raw().await;
        let me = |secret: &'static str| {
            let mut h = ME.to_vec();
            h.push((super::PROXY_SECRET_HEADER, secret));
            h
        };
        // Right headers, no secret: as if another program reached the port.
        for path in ["/api/echo", "/", "/index.html", "/manifest.webmanifest"] {
            assert_eq!(
                status(&app, Method::GET, path, &ME).await,
                StatusCode::UNAUTHORIZED,
                "{path} without the secret"
            );
        }
        assert_eq!(
            status(&app, Method::POST, "/mcp", &ME).await,
            StatusCode::UNAUTHORIZED
        );
        let wrong = "wrong-secret-0123456789abcdef0123456789abcdef";
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &me(wrong)).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &me(&PROXY_SECRET[1..])).await,
            StatusCode::UNAUTHORIZED,
            "a prefix of the secret"
        );
        let mut twice = me(PROXY_SECRET);
        twice.push((super::PROXY_SECRET_HEADER, wrong));
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &twice).await,
            StatusCode::UNAUTHORIZED,
            "the secret sent twice"
        );
        assert_eq!(
            status(&app, Method::GET, "/api/echo", &me(PROXY_SECRET)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, Method::GET, "/healthz", &[]).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn only_the_owner_gets_in() {
        let app = TestApp::with_proxy().await;
        for user in ["Someone", "nikhil", "Nikhil2"] {
            let h = [
                ("x-auth-user", user),
                ("x-auth-via", "session"),
                ("x-auth-scope", "read-write"),
            ];
            for (method, uri) in [
                (Method::GET, "/api/echo"),
                (Method::GET, "/api/me"),
                (Method::POST, "/api/echo"),
            ] {
                assert_eq!(
                    status(&app, method.clone(), uri, &h).await,
                    StatusCode::FORBIDDEN,
                    "{user} {method} {uri}"
                );
            }
        }
        assert_eq!(
            status(&app, Method::GET, "/api/me", &ME).await,
            StatusCode::OK
        );
    }

    #[test]
    fn the_owner_must_be_named() {
        assert!(super::Owner::new("").is_err());
        assert!(super::Owner::new("  ").is_err());
        assert!(super::Owner::new(" Nikhil ").unwrap().is("Nikhil"));
    }

    /// A server with the default headers: `Remote-User` only.
    async fn plain_proxy() -> TestApp {
        let headers = super::IdentityHeaders::new(super::IdentityHeaders::DEFAULT_USER, None, None);
        TestApp::on(
            crate::db::Db::open_in_memory().unwrap(),
            super::Auth::Proxy {
                secrets: super::ProxySecrets::new(vec![PROXY_SECRET.into()]).unwrap(),
                owner: super::Owner::new("Nikhil").unwrap(),
                headers: headers.unwrap(),
            },
        )
        .await
    }

    async fn me_as(app: &TestApp, headers: &[(&str, &str)]) -> (StatusCode, serde_json::Value) {
        let mut h = headers.to_vec();
        h.push((super::PROXY_SECRET_HEADER, PROXY_SECRET));
        app.request_with(Method::GET, "/api/me", None, &h).await
    }

    #[tokio::test]
    async fn any_proxy_that_sets_remote_user_works() {
        let app = plain_proxy().await;
        let (code, me) = me_as(&app, &[("remote-user", "Nikhil")]).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(me["via"], "session");
        assert_eq!(me["scope"], "read-write", "no scope header set: may write");
        // Another proxy's header names mean nothing here.
        let (code, _) = me_as(&app, &[("x-auth-user", "Nikhil")]).await;
        assert_eq!(code, StatusCode::UNAUTHORIZED);
        let mut h = vec![("remote-user", "Nikhil")];
        h.push((super::PROXY_SECRET_HEADER, PROXY_SECRET));
        let (code, _) = app
            .request_with(
                Method::POST,
                "/api/echo",
                Some(serde_json::json!({"hello": "kite"})),
                &h,
            )
            .await;
        assert_eq!(code, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn agents_and_scopes_come_from_their_headers() {
        let app = TestApp::with_proxy().await;
        let (_, me) = me_as(&app, &[("x-auth-user", "Nikhil"), ("x-auth-agent", "n8n")]).await;
        assert_eq!(me["via"], "token");
        assert_eq!(me["token"], "n8n");
        assert_eq!(me["scope"], "read", "scope header set but missing");
        for person in ["-", "", " "] {
            let (_, me) = me_as(
                &app,
                &[
                    ("x-auth-user", "Nikhil"),
                    ("x-auth-agent", person),
                    ("x-auth-scope", "read-write"),
                ],
            )
            .await;
            assert_eq!(me["via"], "session", "{person:?}");
            assert_eq!(me["token"], "-");
            assert_eq!(me["scope"], "read-write");
        }
        let (_, me) = me_as(
            &app,
            &[("x-auth-user", "Nikhil"), ("x-auth-scope", "admin")],
        )
        .await;
        assert_eq!(me["scope"], "read", "unknown scopes read only");
    }

    #[tokio::test]
    async fn an_identity_header_sent_twice_is_refused() {
        let app = TestApp::with_proxy().await;
        for twice in ["x-auth-user", "x-auth-agent", "x-auth-scope"] {
            let mut h = vec![
                ("x-auth-user", "Nikhil"),
                ("x-auth-agent", "n8n"),
                ("x-auth-scope", "read"),
            ];
            h.push((
                twice,
                if twice == "x-auth-user" {
                    "Nikhil"
                } else {
                    "-"
                },
            ));
            let (code, _) = me_as(&app, &h).await;
            assert_eq!(code, StatusCode::UNAUTHORIZED, "{twice}");
        }
    }

    #[test]
    fn header_settings_are_checked() {
        use super::IdentityHeaders as H;
        assert!(H::new("Remote-User", None, None).is_ok());
        assert!(
            H::new("Remote-User", Some(""), Some(" "))
                .unwrap()
                .agent
                .is_none()
        );
        assert!(H::new("bad header", None, None).is_err());
        assert!(H::new("", None, None).is_err());
        assert!(
            H::new("A", Some("a"), None).is_err(),
            "names differ by case only"
        );
        assert!(H::new("A", None, Some("A")).is_err());
        assert!(H::new("X-Kite-Proxy-Secret", None, None).is_err());
        assert!(H::new("A", Some("X-Kite-Proxy-Secret"), None).is_err());
    }

    #[tokio::test]
    async fn a_second_secret_works_while_rotating() {
        let old = "old-secret-0123456789abcdef0123456789abcdef";
        let new = "new-secret-0123456789abcdef0123456789abcdef";
        let secrets = super::ProxySecrets::new(vec![old.into(), new.into()]).unwrap();
        let app = TestApp::on(
            crate::db::Db::open_in_memory().unwrap(),
            super::Auth::Proxy {
                secrets,
                owner: super::Owner::new(crate::testutil::OWNER).unwrap(),
                headers: crate::testutil::headers(),
            },
        )
        .await;
        for secret in [old, new] {
            let mut h = ME.to_vec();
            h.push((super::PROXY_SECRET_HEADER, secret));
            assert_eq!(
                status(&app, Method::GET, "/api/echo", &h).await,
                StatusCode::OK
            );
        }
    }

    #[test]
    fn weak_or_odd_secrets_are_refused() {
        use super::ProxySecrets;
        let good = "a".repeat(ProxySecrets::MIN_LEN);
        assert!(ProxySecrets::new(vec![good.clone()]).is_ok());
        assert!(ProxySecrets::new(vec![]).is_err(), "none");
        assert!(
            ProxySecrets::new(vec![good.clone(), good.clone(), good.clone()]).is_err(),
            "three"
        );
        assert!(
            ProxySecrets::new(vec!["a".repeat(ProxySecrets::MIN_LEN - 1)]).is_err(),
            "too short"
        );
        assert!(
            ProxySecrets::new(vec![format!("{good} x")]).is_err(),
            "a space"
        );
        let shown = format!("{:?}", ProxySecrets::new(vec![good.clone()]).unwrap());
        assert!(!shown.contains(&good), "Debug must not print the secret");
    }

    #[cfg(unix)]
    #[test]
    fn the_secret_file_must_be_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        let secret = "s".repeat(64);
        std::fs::write(&path, format!("{secret}\n\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = super::ProxySecrets::from_file(&path).unwrap_err();
        assert!(err.to_string().contains("chmod 600"), "{err:#}");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let secrets = super::ProxySecrets::from_file(&path).unwrap();
        assert!(secrets.matches(secret.as_bytes()));
        assert!(!format!("{err:#}").contains(&secret));
    }

    #[cfg(unix)]
    #[test]
    fn systemd_credentials_may_be_group_readable_but_not_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let creds = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let secret = "s".repeat(64);
        let mode = |path: &std::path::Path, m: u32| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(m)).unwrap()
        };
        let path = creds.path().join("proxy-secret");
        std::fs::write(&path, &secret).unwrap();

        // LoadCredential= hands the file over as 0440.
        mode(&path, 0o440);
        let secrets = super::ProxySecrets::from_file_in(&path, Some(creds.path())).unwrap();
        assert!(secrets.matches(secret.as_bytes()));
        mode(&path, 0o444);
        let err = super::ProxySecrets::from_file_in(&path, Some(creds.path())).unwrap_err();
        assert!(err.to_string().contains("chmod 600"), "{err:#}");

        // The same mode outside the credentials directory is refused.
        mode(&path, 0o440);
        let err = super::ProxySecrets::from_file_in(&path, Some(elsewhere.path())).unwrap_err();
        assert!(err.to_string().contains("chmod 600"), "{err:#}");
        let err = super::ProxySecrets::from_file_in(&path, None).unwrap_err();
        assert!(err.to_string().contains("chmod 600"), "{err:#}");
    }
}
