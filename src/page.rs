//! Reading a shared link's page: its title, description and paragraphs,
//! so a link you share is analyzed on what it says, not only its address.
//! An X post is read through X's oEmbed endpoint (`share.x_oembed_url`),
//! which gives the post's text with no key; kite never reads x.com itself.
//!
//! Pages are fetched like everything else kite reads (see [`crate::fetch`]):
//! a shared link, or a redirect from it, can't make kite reach this machine
//! or a private network unless `http.private_addresses` is on.

use serde_json::Value;

use crate::{AppState, settings};

/// What kite read from a page. Empty fields weren't found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub text: String,
    pub author: String,
}

/// The settings a read takes.
struct Ask {
    on: bool,
    oembed: String,
    max_bytes: u64,
}

/// Reads `url`'s page, or the post's text for an X post. `Err` says why
/// not, in a few words.
pub async fn read(state: &AppState, url: &str) -> Result<Page, String> {
    let ask = state
        .db
        .call(|c| {
            Ok(Ask {
                on: settings::get(c, "share.read_pages")?
                    .as_bool()
                    .unwrap_or(false),
                oembed: settings::text(c, "share.x_oembed_url")?,
                max_bytes: settings::int(c, "share.page_kb")?.max(1) as u64 * 1024,
            })
        })
        .await
        .map_err(|e| format!("{e:#}"))?;
    if !ask.on {
        return Err("reading pages is off".into());
    }
    let parsed = url::Url::parse(url).map_err(|_| "not a web address".to_owned())?;
    if is_x_post(&parsed) {
        if ask.oembed.is_empty() {
            return Err("X posts aren't read: share.x_oembed_url is empty".into());
        }
        return x_post(state, &ask, url).await;
    }
    let page = get(state, url, &ask, &["html"]).await?;
    if page.skipped {
        let kind = page.content_type.split(';').next().unwrap_or_default();
        return Err(format!("it's {kind}, not a page"));
    }
    Ok(of_html(&page.body))
}

/// GETs the start of `url` (the smaller of `share.page_kb` and
/// `http.max_kb`), reading the body only if its type has one of `types`.
async fn get(
    state: &AppState,
    url: &str,
    ask: &Ask,
    types: &[&str],
) -> Result<crate::fetch::Answer, String> {
    let mut req = crate::fetch::Ask::load(state, url)
        .await
        .map_err(|e| format!("{e:#}"))?;
    req.accept =
        Some("text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.5".to_owned());
    req.max_bytes = req.max_bytes.min(ask.max_bytes);
    req.types = types.iter().map(|t| (*t).to_owned()).collect();
    let res = state.fetch.get(req).await?;
    if !res.ok() {
        return Err(format!(
            "it answered {}",
            crate::fetch::status_text(res.status)
        ));
    }
    Ok(res)
}

/// An X (or Twitter) post's address: `/{user}/status/{id}`.
pub fn is_x_post(url: &url::Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("mobile."))
        .unwrap_or(&host);
    if host != "x.com" && host != "twitter.com" {
        return false;
    }
    let parts: Vec<&str> = url
        .path_segments()
        .map(Iterator::collect)
        .unwrap_or_default();
    parts.len() >= 3
        && !parts[0].is_empty()
        && parts[1] == "status"
        && !parts[2].is_empty()
        && parts[2].bytes().all(|b| b.is_ascii_digit())
}

/// The longest title kite makes from a post's text.
const POST_TITLE: usize = 120;

/// An X post's text and author, through oEmbed.
async fn x_post(state: &AppState, ask: &Ask, url: &str) -> Result<Page, String> {
    let mut call = url::Url::parse(&ask.oembed)
        .map_err(|_| "share.x_oembed_url isn't an address".to_owned())?;
    call.query_pairs_mut()
        .append_pair("url", url)
        .append_pair("omit_script", "true")
        .append_pair("dnt", "true");
    let body = get(state, call.as_str(), ask, &[]).await?.body;
    let v: Value =
        serde_json::from_str(&body).map_err(|_| "X's oEmbed answer wasn't JSON".to_owned())?;
    let text = post_text(v["html"].as_str().unwrap_or_default());
    if text.is_empty() {
        return Err("X's oEmbed answer had no post text".into());
    }
    let first = text.lines().next().unwrap_or_default();
    Ok(Page {
        title: crate::feed::clip(first, POST_TITLE),
        author: v["author_name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned(),
        text,
    })
}

/// The post's own words in an oEmbed blockquote: its `<p>`, with line
/// breaks kept.
fn post_text(html: &str) -> String {
    let Some(p) = inner(html, "p").into_iter().next() else {
        return String::new();
    };
    let p = p
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    p.lines()
        .map(text_of)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A page's title, author, and its description and paragraphs as text.
pub fn of_html(html: &str) -> Page {
    let title = meta(html, "og:title")
        .or_else(|| meta(html, "twitter:title"))
        .or_else(|| inner(html, "title").into_iter().next().map(|t| text_of(&t)))
        .unwrap_or_default();
    let description = meta(html, "og:description")
        .or_else(|| meta(html, "description"))
        .unwrap_or_default();
    let author = meta(html, "author")
        .or_else(|| meta(html, "article:author"))
        .filter(|a| !a.starts_with("http"))
        .unwrap_or_default();
    // An article's paragraphs, or the page's when it marks none.
    let body = inner(html, "article")
        .into_iter()
        .next()
        .unwrap_or_else(|| html.to_owned());
    let mut parts: Vec<String> = Vec::new();
    if !description.is_empty() {
        parts.push(description);
    }
    for p in inner(&body, "p") {
        let t = text_of(&p);
        if !t.is_empty() && !parts.contains(&t) {
            parts.push(t);
        }
    }
    Page {
        title,
        text: parts.join("\n\n"),
        author,
    }
}

/// The insides of each `<tag ...>...</tag>`, in order, outside scripts
/// and styles. Tags match without regard to case.
fn inner(html: &str, tag: &str) -> Vec<String> {
    let html = without(&without(html, "script"), "style");
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find(&open).map(|i| i + at) {
        let after = i + open.len();
        // `<p>` or `<p class=...>`, not `<pre>`.
        if !lower[after..].starts_with(['>', ' ', '\t', '\n', '\r', '/']) {
            at = after;
            continue;
        }
        let Some(start) = lower[after..].find('>').map(|j| after + j + 1) else {
            break;
        };
        let Some(end) = lower[start..].find(&close).map(|j| start + j) else {
            break;
        };
        out.push(html[start..end].to_owned());
        at = end + close.len();
    }
    out
}

/// `html` with every `<tag>...</tag>` taken out.
fn without(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&open).map(|i| i + at) {
        out.push_str(&html[at..i]);
        match lower[i..].find(&close) {
            Some(j) => at = i + j + close.len(),
            None => return out,
        }
    }
    out.push_str(&html[at..]);
    out
}

/// The content of `<meta property|name="key" content="...">`.
fn meta(html: &str, key: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<meta").map(|i| i + at) {
        let end = lower[i..].find('>').map(|j| i + j)?;
        let tag = &html[i..end];
        let named = attr(tag, "property")
            .or_else(|| attr(tag, "name"))
            .is_some_and(|n| n.eq_ignore_ascii_case(key));
        if named && let Some(c) = attr(tag, "content") {
            let c = text_of(&c);
            if !c.is_empty() {
                return Some(c);
            }
        }
        at = end;
    }
    None
}

/// An attribute's value in a tag, quoted with " or '.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find(name).map(|i| i + at) {
        let before = lower[..i].chars().last();
        let rest = lower[i + name.len()..].trim_start();
        at = i + name.len();
        if !before.is_some_and(char::is_whitespace) || !rest.starts_with('=') {
            continue;
        }
        let value_at = tag.len() - rest.len() + 1;
        let value = tag[value_at..].trim_start();
        let quote = value.chars().next()?;
        if quote != '"' && quote != '\'' {
            return value.split_whitespace().next().map(str::to_owned);
        }
        return value[1..].split(quote).next().map(str::to_owned);
    }
    None
}

/// Text from a bit of HTML. Inline tags like links and bold go without a
/// space, so "the <a>kernel</a>." reads "the kernel.".
fn text_of(html: &str) -> String {
    const INLINE: &[&str] = &[
        "a", "abbr", "b", "bdi", "cite", "code", "em", "i", "kbd", "mark", "q", "s", "small",
        "span", "strong", "sub", "sup", "time", "u", "var",
    ];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag = &rest[i + 1..];
        let Some(end) = tag.find('>') else {
            rest = "";
            break;
        };
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if !INLINE.contains(&name.as_str()) {
            out.push(' ');
        }
        rest = &tag[end + 1..];
    }
    out.push_str(rest);
    entities(&crate::feed::plain(&out))
}

/// Numeric character references, like `&#8217;` and `&#x2019;`.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        let decoded = tail.find(';').filter(|&j| j <= 8).and_then(|j| {
            let n = &tail[..j];
            let code = match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => n.parse().ok()?,
            };
            Some((char::from_u32(code)?, j))
        });
        match decoded {
            Some((ch, j)) => {
                out.push(ch);
                rest = &tail[j + 1..];
            }
            None => {
                out.push_str("&#");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[test]
    fn reads_a_page() {
        let html = r#"<html><head>
            <title>Fallback &amp; title</title>
            <meta property="og:title" content="Attention, made fast">
            <meta name='description' content='How we sped up attention &#8212; by 2x.'>
            <meta name="author" content="Ada">
            <script>var p = "<p>not this</p>";</script>
            <style>p { color: red }</style>
            </head><body>
            <nav><p>Menu</p></nav>
            <article><h1>Attention</h1>
              <p class="lead">We rewrote the <b>kernel</b>.</p>
              <pre>code</pre>
              <P>It&#x2019;s twice as fast.</P>
            </article></body></html>"#;
        let p = of_html(html);
        assert_eq!(p.title, "Attention, made fast");
        assert_eq!(p.author, "Ada");
        assert_eq!(
            p.text,
            "How we sped up attention \u{2014} by 2x.\n\nWe rewrote the kernel.\n\nIt\u{2019}s twice as fast."
        );

        let bare = of_html("<title>Only a title</title><p>One</p><p>Two</p>");
        assert_eq!(bare.title, "Only a title");
        assert_eq!(bare.text, "One\n\nTwo");
    }

    #[test]
    fn reads_an_x_post_from_oembed() {
        let html = r#"<blockquote class="twitter-tweet" data-dnt="true"><p lang="en" dir="ltr">FlashAttention 4 is out &amp; it&#39;s fast<br><br>Details: <a href="https://t.co/x">t.co/x</a></p>&mdash; Tri Dao (@tri_dao) <a href="https://twitter.com/tri_dao/status/1">May 1, 2026</a></blockquote>"#;
        assert_eq!(
            post_text(html),
            "FlashAttention 4 is out & it's fast\nDetails: t.co/x"
        );
    }

    #[test]
    fn knows_x_posts() {
        assert!(is_x_post(&u("https://x.com/tri_dao/status/1234567890")));
        assert!(is_x_post(&u("https://twitter.com/a/status/1?s=20")));
        assert!(is_x_post(&u(
            "https://mobile.twitter.com/a/status/12/photo/1"
        )));
        assert!(!is_x_post(&u("https://x.com/tri_dao")));
        assert!(!is_x_post(&u("https://x.com/a/status/abc")));
        assert!(!is_x_post(&u("https://notx.com/a/status/1")));
    }
}
