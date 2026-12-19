//! Every page, feed and API kite reads from another site goes through here,
//! so one place decides where kite may connect.
//!
//! Unless `http.private_addresses` is on, kite reaches public addresses
//! only. Each address is checked as written (`localhost`, `.internal` and
//! dotless names, private IP addresses), then again as it resolves: the
//! address kite connects to is the one it checked, so a public name that
//! points inside, or changes to point inside after the check, is refused.
//! Redirects are followed one by one, and every hop gets the same checks.
//! Bodies are read up to `http.max_kb`.
//!
//! The model API kite analyzes with isn't fetched here: it's an address
//! you set, and may well be on your own network.
//!
//! On a server, fetching runs in its own process, `kite fetch`, as its own
//! user with no access to kite's database, keys or files, and with private
//! networks walled off by the system (deploy/kite-fetch.service). kite
//! sends it one [`Ask`] per connection over a local socket
//! (`KITE_FETCHER`) and gets one [`Answer`] back: the status, where it
//! ended up, the content type and the text.

use std::error::Error as StdError;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{AppState, settings};

/// The largest `http.max_kb` setting.
pub const MAX_KB: i64 = 102_400;
/// The most redirects `http.max_redirects` allows.
pub const MAX_REDIRECTS: i64 = 20;
/// The longest `http.timeout_seconds` setting.
pub const MAX_SECONDS: i64 = 600;

/// One GET. Built by [`Ask::load`] from kite's settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Ask {
    pub url: String,
    /// The `Accept` header, if any.
    #[serde(default)]
    pub accept: Option<String>,
    #[serde(default)]
    pub if_none_match: Option<String>,
    #[serde(default)]
    pub if_modified_since: Option<String>,
    /// Read the body only if the content type has one of these in it (or
    /// says nothing); empty reads any.
    #[serde(default)]
    pub types: Vec<String>,
    pub max_bytes: u64,
    pub timeout_ms: u64,
    pub max_redirects: u32,
    /// Whether private addresses may be reached.
    #[serde(default)]
    pub private: bool,
}

impl Ask {
    /// A GET of `url` with the limits in kite's settings.
    pub async fn load(state: &AppState, url: &str) -> anyhow::Result<Self> {
        let url = url.to_owned();
        state
            .db
            .call(move |c| {
                Ok(Ask {
                    url,
                    accept: None,
                    if_none_match: None,
                    if_modified_since: None,
                    types: Vec::new(),
                    max_bytes: settings::int(c, "http.max_kb")?.clamp(1, MAX_KB) as u64 * 1024,
                    timeout_ms: settings::int(c, "http.timeout_seconds")?.clamp(1, MAX_SECONDS)
                        as u64
                        * 1000,
                    max_redirects: settings::int(c, "http.max_redirects")?.clamp(0, MAX_REDIRECTS)
                        as u32,
                    private: settings::get(c, "http.private_addresses")?
                        .as_bool()
                        .unwrap_or(false),
                })
            })
            .await
    }

    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout_ms = t.as_millis().clamp(1, MAX_SECONDS as u128 * 1000) as u64;
        self
    }

    /// Never past the limits a fetch may ask for, whoever built it.
    fn clamped(mut self) -> Self {
        self.max_bytes = self.max_bytes.clamp(1, MAX_KB as u64 * 1024);
        self.timeout_ms = self.timeout_ms.clamp(1, MAX_SECONDS as u64 * 1000);
        self.max_redirects = self.max_redirects.min(MAX_REDIRECTS as u32);
        self
    }
}

/// What a GET got back.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// Where it ended up, after redirects.
    pub url: String,
    /// Lowercased; empty if the site sent none.
    pub content_type: String,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    /// As text; bytes that aren't UTF-8 are replaced.
    pub body: String,
    /// The body was longer than `max_bytes`, and this is its start.
    #[serde(default)]
    pub cut: bool,
    /// The content type wasn't one of `types`, so the body wasn't read.
    #[serde(default)]
    pub skipped: bool,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Where kite's fetches happen: in kite itself, or in a separate fetch
/// service (`kite fetch`) kite reaches over a local socket.
#[derive(Clone)]
pub struct Fetcher(Arc<Way>);

enum Way {
    Here(Clients),
    Service(PathBuf),
}

impl Fetcher {
    /// Fetches in this process.
    pub fn here() -> Self {
        Self(Arc::new(Way::Here(Clients::new())))
    }

    /// Fetches through the fetch service listening on `socket`.
    pub fn service(socket: PathBuf) -> Self {
        Self(Arc::new(Way::Service(socket)))
    }

    /// GETs `ask.url`. `Err` says why not, in a few words, never with the
    /// address (it may hold a key).
    pub async fn get(&self, ask: Ask) -> Result<Answer, String> {
        match &*self.0 {
            Way::Here(clients) => clients.get(ask).await,
            Way::Service(socket) => through(socket, ask.clamped()).await,
        }
    }
}

/// The longest request line the fetch service reads.
const MAX_ASK: u64 = 64 * 1024;

/// Sends `ask` to the fetch service on `socket` and reads its answer.
async fn through(socket: &Path, ask: Ask) -> Result<Answer, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // The service's own timeout ends the fetch; this only covers the
    // service not answering at all.
    let limit = Duration::from_millis(ask.timeout_ms) + Duration::from_secs(5);
    // JSON may spell a byte of the body in up to six.
    let cap = ask.max_bytes * 6 + MAX_ASK;
    let talk = async {
        let mut s = tokio::net::UnixStream::connect(socket)
            .await
            .map_err(|_| "couldn't reach kite's fetch service".to_owned())?;
        let mut line = serde_json::to_vec(&ask).map_err(|e| e.to_string())?;
        line.push(b'\n');
        s.write_all(&line)
            .await
            .map_err(|_| "kite's fetch service hung up".to_owned())?;
        let mut buf = Vec::new();
        (&mut s)
            .take(cap)
            .read_to_end(&mut buf)
            .await
            .map_err(|_| "kite's fetch service hung up".to_owned())?;
        serde_json::from_slice::<Result<Answer, String>>(&buf)
            .map_err(|_| "kite's fetch service sent something kite can't read".to_owned())?
    };
    tokio::time::timeout(limit, talk)
        .await
        .unwrap_or_else(|_| Err("it took too long".into()))
}

/// Runs the fetch service: listens on `socket` (made readable and writable
/// by its owner and group only), and answers each connection's one
/// request. It reads no settings and opens no database; every limit comes
/// with the request, within [`Ask`]'s bounds.
pub async fn serve(socket: &Path) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::os::unix::fs::PermissionsExt;
    // A socket left by a run that didn't stop cleanly.
    if std::fs::symlink_metadata(socket).is_ok_and(|m| {
        use std::os::unix::fs::FileTypeExt;
        m.file_type().is_socket()
    }) {
        std::fs::remove_file(socket)?;
    }
    let listener = tokio::net::UnixListener::bind(socket)
        .with_context(|| format!("listening on {}", socket.display()))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o660))?;
    tracing::info!(socket = %socket.display(), version = env!("CARGO_PKG_VERSION"), "kite fetch service listening");
    let clients = Arc::new(Clients::new());
    loop {
        let (stream, _) = listener.accept().await?;
        let clients = clients.clone();
        tokio::spawn(async move {
            if let Err(e) = answer(&clients, stream).await {
                tracing::warn!(error = %e, "a fetch request broke off");
            }
        });
    }
}

async fn answer(clients: &Clients, stream: tokio::net::UnixStream) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = stream.into_split();
    let mut line = String::new();
    BufReader::new(r.take(MAX_ASK)).read_line(&mut line).await?;
    let out = match serde_json::from_str::<Ask>(&line) {
        Ok(ask) => {
            let host = url::Url::parse(&ask.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default();
            let out = clients.get(ask).await;
            match &out {
                Ok(a) => tracing::debug!(%host, status = a.status, bytes = a.body.len(), "fetched"),
                Err(e) => tracing::info!(%host, error = %e, "not fetched"),
            }
            out
        }
        Err(_) => Err("kite's fetch service couldn't read the request".to_owned()),
    };
    w.write_all(&serde_json::to_vec(&out).unwrap_or_default())
        .await?;
    w.shutdown().await
}

/// Two clients: one that resolves names to public addresses only, and one
/// for when private addresses are allowed. Neither follows redirects or
/// uses a proxy on its own: [`Clients::get`] does the following, checking
/// every hop.
struct Clients {
    public: reqwest::Client,
    any: reqwest::Client,
}

impl Clients {
    fn new() -> Self {
        Self {
            public: client(true),
            any: client(false),
        }
    }

    async fn get(&self, ask: Ask) -> Result<Answer, String> {
        let ask = ask.clamped();
        let limit = Duration::from_millis(ask.timeout_ms);
        tokio::time::timeout(limit, self.follow(&ask))
            .await
            .unwrap_or_else(|_| Err("it took too long".into()))
    }

    async fn follow(&self, ask: &Ask) -> Result<Answer, String> {
        let mut url = url::Url::parse(&ask.url).map_err(|_| "it isn't a web address".to_owned())?;
        let client = if ask.private { &self.any } else { &self.public };
        for hop in 0..=ask.max_redirects {
            check(&url, ask.private)?;
            let mut req = client.get(url.clone());
            if let Some(a) = &ask.accept {
                req = req.header(reqwest::header::ACCEPT, a);
            }
            if hop == 0 {
                if let Some(e) = &ask.if_none_match {
                    req = req.header(reqwest::header::IF_NONE_MATCH, e);
                }
                if let Some(at) = &ask.if_modified_since {
                    req = req.header(reqwest::header::IF_MODIFIED_SINCE, at);
                }
            }
            let res = req.send().await.map_err(|e| describe(&e))?;
            let status = res.status();
            if status.is_redirection() && status != reqwest::StatusCode::NOT_MODIFIED {
                let to = res
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| format!("it answered {status} with nowhere to go"))?;
                url = url
                    .join(to)
                    .map_err(|_| "it redirected to something that isn't an address".to_owned())?;
                continue;
            }
            return read(res, url, ask).await;
        }
        Err(format!(
            "it redirected more than {} times (http.max_redirects)",
            ask.max_redirects
        ))
    }
}

async fn read(mut res: reqwest::Response, url: url::Url, ask: &Ask) -> Result<Answer, String> {
    let header = |name: reqwest::header::HeaderName| {
        res.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let mut out = Answer {
        status: res.status().as_u16(),
        url: url.to_string(),
        content_type: header(reqwest::header::CONTENT_TYPE)
            .unwrap_or_default()
            .to_ascii_lowercase(),
        etag: header(reqwest::header::ETAG),
        last_modified: header(reqwest::header::LAST_MODIFIED),
        ..Answer::default()
    };
    if !ask.types.is_empty()
        && !out.content_type.is_empty()
        && !ask
            .types
            .iter()
            .any(|t| out.content_type.contains(t.as_str()))
    {
        out.skipped = true;
        return Ok(out);
    }
    let max = ask.max_bytes as usize;
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| describe(&e))? {
        let room = max - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            out.cut = true;
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    out.body = String::from_utf8_lossy(&bytes).into_owned();
    Ok(out)
}

/// kite's client for other sites: no redirects or proxies of its own, and
/// with `public_only`, names resolve to public addresses only.
fn client(public_only: bool) -> reqwest::Client {
    crate::http_client(|b| {
        let b = b.redirect(reqwest::redirect::Policy::none()).no_proxy();
        if public_only {
            b.dns_resolver(Arc::new(PublicOnly))
        } else {
            b
        }
    })
}

/// Refused because of where it points. Kept in reqwest's error chain so
/// the message comes through.
#[derive(Debug)]
struct Blocked(String);

impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl StdError for Blocked {}

/// Resolves a name and keeps its public addresses. The client connects
/// only to what this returns, so the address checked is the one used.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            type Failure = Box<dyn StdError + Send + Sync>;
            let blocked = |why: &str| -> Failure { Box::new(Blocked(why.to_owned())) };
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|_| blocked("its name didn't resolve"))?
                .collect();
            let ok: Vec<SocketAddr> = found.into_iter().filter(|a| public(a.ip())).collect();
            if ok.is_empty() {
                return Err(blocked("it's on a private address"));
            }
            Ok(Box::new(ok.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Says why a request failed, in a few words and without the address.
fn describe(e: &reqwest::Error) -> String {
    let mut source = e.source();
    while let Some(s) = source {
        if let Some(b) = s.downcast_ref::<Blocked>() {
            return b.0.clone();
        }
        source = s.source();
    }
    if e.is_timeout() {
        "it took too long".into()
    } else if e.is_connect() {
        "couldn't connect".into()
    } else if e.is_body() || e.is_decode() {
        "the answer broke off".into()
    } else {
        "the request failed".into()
    }
}

/// Whether kite may GET `url`: http or https, and unless `private`, an
/// address that isn't this machine or a private network as written.
pub fn check(url: &url::Url, private: bool) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http and https addresses are read".into());
    }
    if url.host().is_none() {
        return Err("it has no host".into());
    }
    if !private && inside(url) {
        return Err("it's on a private address".into());
    }
    Ok(())
}

/// Whether the address is this machine or a private network, as written.
pub fn inside(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|end| d.ends_with(end))
                || !d.contains('.')
        }
        Some(url::Host::Ipv4(ip)) => !public(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => !public(IpAddr::V6(ip)),
        None => true,
    }
}

/// Whether an address is on the public internet: not this machine, a
/// private or shared network (100.64.0.0/10, which tailnets use), link
/// local, multicast or reserved, in IPv4 or IPv6, IPv4 inside IPv6
/// included.
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => public_v6(v),
    }
}

fn public_v4(v: Ipv4Addr) -> bool {
    let [a, b, c, _] = v.octets();
    !(v.is_loopback()
        || v.is_private()
        || v.is_link_local()
        || v.is_unspecified()
        || v.is_broadcast()
        || v.is_documentation()
        || v.is_multicast()
        || a == 0 // this network
        || a >= 240 // reserved
        || (a == 100 && (b & 0xc0) == 64) // shared address space
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 198 && (b & 0xfe) == 18)) // benchmarking
}

fn public_v6(v: Ipv6Addr) -> bool {
    let s = v.segments();
    let embedded = |hi: u16, lo: u16| Ipv4Addr::from(((hi as u32) << 16) | lo as u32);
    if let Some(v4) = v.to_ipv4_mapped() {
        return public_v4(v4);
    }
    // IPv4-compatible (::a.b.c.d) and NAT64 (64:ff9b::a.b.c.d).
    if s[..6] == [0, 0, 0, 0, 0, 0] && !v.is_loopback() && !v.is_unspecified() {
        return public_v4(embedded(s[6], s[7]));
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(embedded(s[6], s[7]));
    }
    // 6to4 (2002:a.b.c.d::).
    if s[0] == 0x2002 {
        return public_v4(embedded(s[1], s[2]));
    }
    !(v.is_loopback()
        || v.is_unspecified()
        || v.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local
        || (s[0] & 0xffc0) == 0xfe80 // link local
        || (s[0] & 0xffc0) == 0xfec0 // site local
        || (s[0] == 0x2001 && s[1] == 0x0db8)) // documentation
}

/// GETs with kite's settings, checks the answer is a 2xx and whole, and
/// returns it. `what` names the site in errors.
pub async fn get_ok(state: &AppState, ask: Ask, what: &str) -> anyhow::Result<Answer> {
    let a = state
        .fetch
        .get(ask)
        .await
        .map_err(|e| anyhow::anyhow!("couldn't reach {what}: {e}"))?;
    ensure_whole(&a, what)?;
    Ok(a)
}

/// `Err` unless the answer is a 2xx (or 304) and not cut short.
pub fn ensure_whole(a: &Answer, what: &str) -> anyhow::Result<()> {
    if !a.ok() && a.status != 304 {
        anyhow::bail!("{what} answered {}", status_text(a.status));
    }
    if a.cut {
        anyhow::bail!("{what} sent more than kite reads (http.max_kb)");
    }
    Ok(())
}

/// `404 Not Found`, as reqwest says it.
pub fn status_text(code: u16) -> String {
    reqwest::StatusCode::from_u16(code)
        .map(|s| s.to_string())
        .unwrap_or_else(|_| code.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::Router;
    use axum::response::{IntoResponse, Redirect};
    use axum::routing::get;

    /// A site on loopback: `/page` is HTML, `/big` is 64 KB, `/pdf` is a
    /// PDF, `/to?u=` redirects there, `/loop` redirects to itself.
    pub async fn fake_site() -> String {
        let app = Router::new()
            .route(
                "/page",
                get(|| async {
                    (
                        [
                            ("content-type", "text/html; charset=utf-8"),
                            ("etag", "\"v1\""),
                        ],
                        "<title>Hi</title>",
                    )
                }),
            )
            .route("/big", get(|| async { "x".repeat(64 * 1024) }))
            .route(
                "/pdf",
                get(|| async { ([("content-type", "application/pdf")], "%PDF-1.7") }),
            )
            .route(
                "/to",
                get(
                    |axum::extract::Query(q): axum::extract::Query<
                        std::collections::HashMap<String, String>,
                    >| async move { Redirect::temporary(&q["u"]).into_response() },
                ),
            )
            .route("/loop", get(|| async { Redirect::temporary("/loop") }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    pub fn ask(url: &str, private: bool) -> Ask {
        Ask {
            url: url.into(),
            accept: None,
            if_none_match: None,
            if_modified_since: None,
            types: Vec::new(),
            max_bytes: 1024 * 1024,
            timeout_ms: 5000,
            max_redirects: 3,
            private,
        }
    }

    #[test]
    fn knows_private_addresses() {
        let inside_ = |u: &str| inside(&url::Url::parse(u).unwrap());
        for u in [
            "http://localhost/",
            "http://LOCALHOST./x",
            "http://app.localhost/",
            "http://printer.local/",
            "http://metadata.google.internal/",
            "http://nas.lan/",
            "http://router.home.arpa/",
            "http://intranet/",
            "http://127.0.0.1/",
            "http://10.1.2.3/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://100.127.255.254/",
            "http://0.0.0.0/",
            "http://0.1.2.3/",
            "http://224.0.0.1/",
            "http://240.0.0.1/",
            "http://198.18.0.1/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[ff02::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::127.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[2002:c0a8:101::]/",
            "http://[2001:db8::1]/",
        ] {
            assert!(inside_(u), "{u}");
        }
        for u in [
            "https://blog.example.com/post",
            "http://8.8.8.8/",
            "http://100.128.0.1/",
            "http://[2606:4700::1111]/",
            "http://[::ffff:8.8.8.8]/",
            "http://[64:ff9b::808:808]/",
        ] {
            assert!(!inside_(u), "{u}");
        }
    }

    #[test]
    fn only_web_addresses() {
        for u in [
            "file:///etc/passwd",
            "ftp://example.com/x",
            "gopher://example.com/",
        ] {
            assert!(check(&url::Url::parse(u).unwrap(), true).is_err(), "{u}");
        }
        assert!(check(&url::Url::parse("http://127.0.0.1/").unwrap(), true).is_ok());
        assert!(check(&url::Url::parse("http://127.0.0.1/").unwrap(), false).is_err());
    }

    #[tokio::test]
    async fn names_resolve_to_public_addresses_only() {
        use reqwest::dns::Resolve;
        let err = PublicOnly
            .resolve("localhost".parse().unwrap())
            .await
            .err()
            .unwrap();
        assert_eq!(err.to_string(), "it's on a private address");
    }

    #[tokio::test]
    async fn reads_a_page() {
        let site = fake_site().await;
        let a = Fetcher::here()
            .get(ask(&format!("{site}/page"), true))
            .await
            .unwrap();
        assert_eq!(a.status, 200);
        assert_eq!(a.body, "<title>Hi</title>");
        assert_eq!(a.content_type, "text/html; charset=utf-8");
        assert_eq!(a.etag.as_deref(), Some("\"v1\""));
        assert!(!a.cut && !a.skipped);
    }

    #[tokio::test]
    async fn refuses_private_addresses_unless_allowed() {
        let site = fake_site().await;
        let f = Fetcher::here();
        let err = f
            .get(ask(&format!("{site}/page"), false))
            .await
            .unwrap_err();
        assert_eq!(err, "it's on a private address");
        let port = site.rsplit(':').next().unwrap();
        let err = f
            .get(ask(&format!("http://localhost:{port}/page"), false))
            .await
            .unwrap_err();
        assert_eq!(err, "it's on a private address");
    }

    #[tokio::test]
    async fn checks_every_redirect() {
        let site = fake_site().await;
        let f = Fetcher::here();
        // Followed, and the answer says where it ended.
        let a = f
            .get(ask(&format!("{site}/to?u=/page"), true))
            .await
            .unwrap();
        assert_eq!(a.body, "<title>Hi</title>");
        assert!(a.url.ends_with("/page"));
        // To another scheme or a private address: refused.
        let err = f
            .get(ask(&format!("{site}/to?u=file:///etc/passwd"), true))
            .await
            .unwrap_err();
        assert_eq!(err, "only http and https addresses are read");
        let err = f.get(ask(&format!("{site}/loop"), true)).await.unwrap_err();
        assert_eq!(err, "it redirected more than 3 times (http.max_redirects)");
        let mut none = ask(&format!("{site}/to?u=/page"), true);
        none.max_redirects = 0;
        assert!(f.get(none).await.unwrap_err().contains("more than 0 times"));
    }

    #[test]
    fn a_redirect_inside_is_refused() {
        // What follow() checks on each hop, for a public start.
        let start = url::Url::parse("https://short.example/x").unwrap();
        for to in [
            "http://127.0.0.1:7001/",
            "http://[::1]/",
            "http://100.100.1.1/",
            "http://otto/",
        ] {
            let next = start.join(to).unwrap();
            assert_eq!(
                check(&next, false).unwrap_err(),
                "it's on a private address",
                "{to}"
            );
        }
    }

    #[tokio::test]
    async fn reads_only_so_much_and_only_what_was_asked_for() {
        let site = fake_site().await;
        let f = Fetcher::here();
        let mut small = ask(&format!("{site}/big"), true);
        small.max_bytes = 1000;
        let a = f.get(small).await.unwrap();
        assert!(a.cut);
        assert_eq!(a.body.len(), 1000);
        let mut pages = ask(&format!("{site}/pdf"), true);
        pages.types = vec!["html".into()];
        let a = f.get(pages).await.unwrap();
        assert!(a.skipped);
        assert_eq!(a.content_type, "application/pdf");
        assert!(a.body.is_empty());
    }

    /// A fetch service on a fresh socket, as `kite fetch` runs it.
    async fn service() -> (tempfile::TempDir, Fetcher) {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("fetch.sock");
        let path = socket.clone();
        tokio::spawn(async move { serve(&path).await.unwrap() });
        for _ in 0..100 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        (dir, Fetcher::service(socket))
    }

    #[tokio::test]
    async fn the_fetch_service_answers_as_kite_would() {
        let site = fake_site().await;
        let (dir, f) = service().await;
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("fetch.sock"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o660);

        let a = f
            .get(ask(&format!("{site}/to?u=/page"), true))
            .await
            .unwrap();
        assert_eq!(a.body, "<title>Hi</title>");
        assert!(a.url.ends_with("/page"));
        let err = f
            .get(ask(&format!("{site}/page"), false))
            .await
            .unwrap_err();
        assert_eq!(err, "it's on a private address");
        let mut small = ask(&format!("{site}/big"), true);
        small.max_bytes = 100;
        assert!(f.get(small).await.unwrap().cut);
    }

    #[tokio::test]
    async fn the_fetch_service_refuses_what_it_cant_read() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (dir, _) = service().await;
        let mut s = tokio::net::UnixStream::connect(dir.path().join("fetch.sock"))
            .await
            .unwrap();
        s.write_all(b"GET / HTTP/1.1\n").await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        assert_eq!(
            out,
            r#"{"Err":"kite's fetch service couldn't read the request"}"#
        );
        let gone = Fetcher::service(dir.path().join("nothing.sock"));
        assert_eq!(
            gone.get(ask("https://a.example/", false))
                .await
                .unwrap_err(),
            "couldn't reach kite's fetch service"
        );
    }

    #[tokio::test]
    async fn kite_reads_sources_through_the_fetch_service() {
        let site = fake_site().await;
        let (_dir, f) = service().await;
        let app = crate::testutil::TestApp::new().await;
        let mut state = app.state();
        state.fetch = f;
        let body =
            crate::sources::get_text(&state, &format!("{site}/page"), Duration::from_secs(5))
                .await
                .unwrap();
        assert_eq!(body, "<title>Hi</title>");
    }

    #[test]
    fn asks_stay_within_bounds() {
        let mut a = ask("https://x.example/", false);
        a.max_bytes = u64::MAX;
        a.timeout_ms = u64::MAX;
        a.max_redirects = u32::MAX;
        let a = a.clamped();
        assert_eq!(a.max_bytes, MAX_KB as u64 * 1024);
        assert_eq!(a.timeout_ms, MAX_SECONDS as u64 * 1000);
        assert_eq!(a.max_redirects, MAX_REDIRECTS as u32);
    }
}
