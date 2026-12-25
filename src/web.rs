//! The web app. `web/` is a Svelte app on mica; `npm run build` there writes
//! `web/dist`, which is embedded in the binary at compile time, so kite is
//! still one file to copy.
//!
//! Every path outside `/api`, `/mcp` and `/healthz` lands here: a built
//! file if one matches, otherwise `index.html`, and the app routes in the
//! browser.

use std::borrow::Cow;

use axum::http::header::{self, HeaderName};
use axum::http::{HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::error::ApiError;

#[derive(RustEmbed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct Dist;

/// Only kite's own files run, and the page talks only to kite. Pictures may
/// come from any https site, because items' thumbnails live on theirs; with
/// no referrer sent, those sites don't learn what you read. Scripts allow
/// confetti's holiday themes (trailing slash so lazy chunks can load).
pub const CSP: &str = "default-src 'self'; \
     script-src 'self' https://nikhil-paleti.github.io/confetti/; style-src 'self'; \
     img-src 'self' https:; font-src 'self'; connect-src 'self'; manifest-src 'self'; \
     object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// A file to serve.
pub struct Asset {
    pub body: Cow<'static, [u8]>,
    pub mime: String,
}

/// The fallback handler: serves the embedded app.
pub async fn serve(method: Method, uri: Uri) -> Response {
    serve_from(&method, uri.path(), |path| {
        Dist::get(path).map(|f| Asset {
            mime: f.metadata.mimetype().to_owned(),
            body: f.data,
        })
    })
}

/// Serves `path` from whatever `lookup` finds. Split out for tests.
pub fn serve_from(method: &Method, path: &str, lookup: impl Fn(&str) -> Option<Asset>) -> Response {
    if path == "/api" || path.starts_with("/api/") || path == "/mcp" {
        return ApiError::NotFound("no such endpoint".into()).into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let file = path.trim_start_matches('/');
    let last = file.rsplit('/').next().unwrap_or_default();
    let (name, asset) = match lookup(file).filter(|_| !file.is_empty()) {
        Some(asset) => (file, asset),
        // A missing file (it has an extension) is a 404, not the app: a
        // stale script tag getting HTML back fails in confusing ways.
        None if last.contains('.') => return StatusCode::NOT_FOUND.into_response(),
        None => match lookup("index.html") {
            Some(index) => ("index.html", index),
            None => return not_built(),
        },
    };
    // Vite puts a content hash in every name under assets/, so those never
    // change; everything else is checked each time.
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut res = asset.body.into_owned().into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&asset.mime)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
    );
    res
}

fn not_built() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "This kite binary was built without its web app. Run `npm ci && npm run build` \
         in web/, then build kite again.\n",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(path: &str) -> Option<Asset> {
        let (body, mime): (&[u8], &str) = match path {
            "index.html" => (b"<!doctype html>app", "text/html"),
            "assets/index-abc123.js" => (b"console.log(1)", "text/javascript"),
            "manifest.webmanifest" => (b"{}", "application/manifest+json"),
            _ => return None,
        };
        Some(Asset {
            body: Cow::Borrowed(body),
            mime: mime.into(),
        })
    }

    fn get(path: &str) -> Response {
        serve_from(&Method::GET, path, files)
    }

    fn header<'a>(res: &'a Response, name: &str) -> &'a str {
        res.headers().get(name).unwrap().to_str().unwrap()
    }

    #[test]
    fn serves_the_app_and_its_files() {
        let res = get("/");
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(header(&res, "content-type"), "text/html");
        assert_eq!(header(&res, "cache-control"), "no-cache");
        assert_eq!(header(&res, "content-security-policy"), CSP);
        let res = get("/interest/rust");
        assert_eq!(res.status(), StatusCode::OK, "app routes get the page");
        let res = get("/assets/index-abc123.js");
        assert_eq!(
            header(&res, "cache-control"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(get("/assets/gone-123.js").status(), StatusCode::NOT_FOUND);
        assert_eq!(get("/api/nope").status(), StatusCode::NOT_FOUND);
        assert_eq!(get("/mcp").status(), StatusCode::NOT_FOUND);
        let post = serve_from(&Method::POST, "/", files);
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
        let bare = serve_from(&Method::GET, "/", |_| None);
        assert_eq!(bare.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
