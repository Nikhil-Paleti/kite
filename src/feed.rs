//! RSS and Atom: arXiv listings, lab and personal blogs, YouTube channel
//! feeds, GitHub releases. One parser for RSS 2.0, RSS 1.0 (RDF) and Atom.

use anyhow::{Context, bail};
use roxmltree::{Document, Node};

use crate::items::Found;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn text_of(n: Option<Node<'_, '_>>) -> String {
    n.map(|n| {
        n.descendants()
            .filter(|d| d.is_text())
            .filter_map(|d| d.text())
            .collect::<String>()
    })
    .unwrap_or_default()
    .trim()
    .to_owned()
}

/// Text from HTML: tags removed, common entities decoded, spaces folded.
pub fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cuts `text` to at most `max` characters, at a word where it can.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(i) if i > max / 2 => format!("{}…", &cut[..i]),
        _ => format!("{cut}…"),
    }
}

/// A feed date in ms since the epoch: RFC 3339 (Atom) or RFC 2822 (RSS).
fn date(s: &str) -> Option<i64> {
    let s = s.trim();
    chrono::DateTime::parse_from_rfc3339(s)
        .or_else(|_| chrono::DateTime::parse_from_rfc2822(s))
        // Feeds often get the weekday wrong; the date itself is enough.
        .or_else(|e| match s.split_once(", ") {
            Some((_, rest)) => chrono::DateTime::parse_from_rfc2822(rest),
            None => Err(e),
        })
        .ok()
        .map(|d| d.timestamp_millis())
}

/// Parses an RSS or Atom document. `max_text` caps each item's text.
pub fn parse(xml: &str, max_text: usize) -> anyhow::Result<Vec<Found>> {
    let doc = Document::parse(xml).context("the feed isn't valid XML")?;
    let root = doc.root_element();
    let entries: Vec<Node<'_, '_>> = match root.tag_name().name() {
        "feed" => root
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "entry")
            .collect(),
        "rss" | "RDF" => root
            .descendants()
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
            .collect(),
        other => bail!("expected an RSS or Atom feed, got <{other}>"),
    };
    Ok(entries
        .into_iter()
        .map(|e| entry(e, max_text))
        .filter(|f| !f.link.is_empty())
        .collect())
}

fn entry(e: Node<'_, '_>, max_text: usize) -> Found {
    // Atom: the alternate link's href; RSS: the link's text, or a guid
    // that's a permalink.
    let link = e
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "link")
        .find_map(|l| match l.attribute("href") {
            Some(href) if l.attribute("rel").is_none_or(|r| r == "alternate") => {
                Some(href.to_owned())
            }
            Some(_) => None,
            None => Some(text_of(Some(l))).filter(|t| !t.is_empty()),
        })
        .or_else(|| {
            child(e, "guid")
                .filter(|g| g.attribute("isPermaLink") != Some("false"))
                .map(|g| text_of(Some(g)))
                .filter(|t| t.starts_with("http"))
        })
        .unwrap_or_default();
    let media = child(e, "group");
    let body = [
        child(e, "summary"),
        child(e, "description"),
        child(e, "content"),
        media.and_then(|m| child(m, "description")),
    ]
    .into_iter()
    .map(text_of)
    .find(|t| !t.is_empty())
    .unwrap_or_default();
    let author = child(e, "author")
        .map(|a| match child(a, "name") {
            Some(n) => text_of(Some(n)),
            None => text_of(Some(a)),
        })
        .or_else(|| child(e, "creator").map(|c| text_of(Some(c))))
        .unwrap_or_default();
    let thumbnail = media
        .and_then(|m| child(m, "thumbnail"))
        .or_else(|| child(e, "thumbnail"))
        .and_then(|t| t.attribute("url"))
        .or_else(|| {
            child(e, "enclosure")
                .filter(|en| {
                    en.attribute("type")
                        .is_some_and(|t| t.starts_with("image/"))
                })
                .and_then(|en| en.attribute("url"))
        })
        .unwrap_or_default()
        .to_owned();
    let published_at = ["published", "pubDate", "date", "updated"]
        .into_iter()
        .find_map(|n| child(e, n).and_then(|d| date(&text_of(Some(d)))));
    Found {
        link: link.trim().to_owned(),
        title: plain(&text_of(child(e, "title"))),
        text: clip(&plain(&body), max_text),
        author: plain(&author),
        thumbnail,
        published_at,
        ..Found::default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:media="http://search.yahoo.com/mrss/">
  <title>A channel</title>
  <entry>
    <title>Writing a CUDA kernel</title>
    <link rel="alternate" href="https://www.youtube.com/watch?v=abc123"/>
    <author><name>Some Channel</name></author>
    <published>2026-12-01T10:00:00+00:00</published>
    <media:group>
      <media:thumbnail url="https://i.ytimg.com/vi/abc123/hqdefault.jpg" width="480" height="360"/>
      <media:description>We write a matmul &amp; profile it.</media:description>
    </media:group>
  </entry>
  <entry>
    <title type="html">Release v1.2 &lt;b&gt;now&lt;/b&gt;</title>
    <link rel="replies" href="https://example.com/comments"/>
    <link href="https://github.com/o/r/releases/tag/v1.2"/>
    <updated>2026-12-02T00:00:00Z</updated>
    <content type="html">&lt;p&gt;Fixes &amp;amp; more&lt;/p&gt;</content>
  </entry>
</feed>"#;

    pub(crate) const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>cs.LG updates on arXiv.org</title>
    <item>
      <title>Speculative decoding, faster</title>
      <link>https://arxiv.org/abs/2412.00001v2</link>
      <description><![CDATA[<p>We make <i>speculative decoding</i> faster.</p>]]></description>
      <dc:creator>A. Author, B. Author</dc:creator>
      <pubDate>Mon, 01 Dec 2026 05:00:00 GMT</pubDate>
    </item>
    <item>
      <title>No link but a permalink guid</title>
      <guid>https://blog.example/post-2</guid>
    </item>
    <item><title>Nothing to open</title><guid isPermaLink="false">x1</guid></item>
  </channel>
</rss>"#;

    #[test]
    fn atom_and_youtube() {
        let got = parse(ATOM, 2000).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].link, "https://www.youtube.com/watch?v=abc123");
        assert_eq!(got[0].author, "Some Channel");
        assert_eq!(got[0].text, "We write a matmul & profile it.");
        assert_eq!(
            got[0].thumbnail,
            "https://i.ytimg.com/vi/abc123/hqdefault.jpg"
        );
        assert_eq!(got[0].published_at, Some(1_796_119_200_000));
        assert_eq!(got[1].link, "https://github.com/o/r/releases/tag/v1.2");
        assert_eq!(got[1].title, "Release v1.2 now");
        assert_eq!(got[1].text, "Fixes & more");
        assert!(got[1].published_at.is_some());
    }

    #[test]
    fn rss_and_arxiv() {
        let got = parse(RSS, 2000).unwrap();
        assert_eq!(got.len(), 2, "the item with nothing to open is skipped");
        assert_eq!(got[0].text, "We make speculative decoding faster.");
        assert_eq!(got[0].author, "A. Author, B. Author");
        assert_eq!(got[0].published_at, Some(1_796_101_200_000));
        assert_eq!(got[1].link, "https://blog.example/post-2");
    }

    #[test]
    fn not_a_feed() {
        assert!(parse("<html><body/></html>", 10).is_err());
        assert!(parse("not xml", 10).is_err());
    }

    #[test]
    fn clipping() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("one two three four", 12), "one two…");
        assert_eq!(plain("a<br/>b &amp;&lt;c&gt;"), "a b &<c>");
    }
}
