//! Canonical addresses, so the same thing found twice is stored once: a
//! story on Hacker News and in a blog's feed, a paper on arXiv and on
//! Hugging Face, a video by its short and long link.

use url::Url;

/// Query parameters that only track where a click came from.
fn is_tracking(key: &str) -> bool {
    key.starts_with("utm_")
        || matches!(
            key,
            "fbclid" | "gclid" | "mc_cid" | "mc_eid" | "ref" | "ref_src" | "si" | "feature"
        )
}

/// arXiv's id without its version: `2401.01234v2` is `2401.01234`.
fn arxiv_id(id: &str) -> Option<String> {
    let id = id.trim_end_matches(".pdf").trim_matches('/');
    if id.is_empty() {
        return None;
    }
    let id = match id.rfind('v') {
        Some(i) if i > 0 && id[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < id.len() => {
            &id[..i]
        }
        _ => id,
    };
    Some(id.to_owned())
}

/// The canonical form of `link`, or `None` when it isn't a web address.
pub fn canonical(link: &str) -> Option<String> {
    let url = Url::parse(link.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(&host)
        .to_owned();
    let path = url.path();

    // Papers: arXiv's abstract page, whichever way the link points at it.
    if host == "arxiv.org" || host == "export.arxiv.org" {
        for prefix in ["/abs/", "/pdf/", "/html/"] {
            if let Some(id) = path.strip_prefix(prefix).and_then(arxiv_id) {
                return Some(format!("https://arxiv.org/abs/{id}"));
            }
        }
    }
    if host == "huggingface.co" {
        if let Some(id) = path.strip_prefix("/papers/").and_then(arxiv_id) {
            if id.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Some(format!("https://arxiv.org/abs/{id}"));
            }
        }
    }

    // Videos: one form for watch pages, short links and shorts.
    let video = match host.as_str() {
        "youtu.be" => Some(path.trim_matches('/').to_owned()),
        "youtube.com" | "music.youtube.com" => {
            if path == "/watch" {
                url.query_pairs()
                    .find(|(k, _)| k == "v")
                    .map(|(_, v)| v.into_owned())
            } else {
                path.strip_prefix("/shorts/")
                    .or_else(|| path.strip_prefix("/live/"))
                    .map(|v| v.trim_matches('/').to_owned())
            }
        }
        _ => None,
    };
    if let Some(v) = video.filter(|v| !v.is_empty()) {
        return Some(format!("https://youtube.com/watch?v={v}"));
    }

    let mut query: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_tracking(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    query.sort();
    let path = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        ""
    };
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let mut out = format!("https://{host}{port}{path}");
    if !query.is_empty() {
        let q = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query)
            .finish();
        out.push('?');
        out.push_str(&q);
    }
    Some(out)
}

/// The host of `link`, lowercased, without `www.`.
pub fn host(link: &str) -> Option<String> {
    let url = Url::parse(link.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> String {
        canonical(s).unwrap()
    }

    #[test]
    fn repeats_look_the_same() {
        assert_eq!(
            c("http://www.Example.com/post/?utm_source=hn&b=2&a=1#top"),
            "https://example.com/post?a=1&b=2"
        );
        assert_eq!(c("https://example.com/"), "https://example.com");
        assert_eq!(
            c("https://example.com:8080/x"),
            "https://example.com:8080/x"
        );
    }

    #[test]
    fn papers_are_arxiv_abstracts() {
        let want = "https://arxiv.org/abs/2401.01234";
        assert_eq!(c("https://arxiv.org/abs/2401.01234v3"), want);
        assert_eq!(c("http://arxiv.org/pdf/2401.01234v1.pdf"), want);
        assert_eq!(c("https://export.arxiv.org/abs/2401.01234"), want);
        assert_eq!(c("https://huggingface.co/papers/2401.01234"), want);
        assert_eq!(
            c("https://huggingface.co/papers"),
            "https://huggingface.co/papers"
        );
    }

    #[test]
    fn videos_are_watch_pages() {
        let want = "https://youtube.com/watch?v=abc123";
        assert_eq!(c("https://youtu.be/abc123?si=xyz"), want);
        assert_eq!(c("https://www.youtube.com/watch?v=abc123&t=30s"), want);
        assert_eq!(c("https://m.youtube.com/shorts/abc123"), want);
    }

    #[test]
    fn only_web_addresses() {
        assert!(canonical("mailto:a@b.c").is_none());
        assert!(canonical("not a link").is_none());
        assert_eq!(
            host("https://www.Blog.example.org/x").unwrap(),
            "blog.example.org"
        );
    }
}
