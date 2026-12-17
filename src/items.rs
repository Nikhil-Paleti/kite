//! What sources find, filtered and stored: noise dropped, repeats merged
//! by canonical address, each item filed under the interests it fits.
//! Nothing here calls a model; matching is plain words.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::{canon, settings};

/// One thing a source found, before kite has looked at it.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub link: String,
    pub title: String,
    pub text: String,
    pub author: String,
    pub thumbnail: String,
    pub points: Option<i64>,
    pub comments_url: String,
    pub published_at: Option<i64>,
    /// Interests the source found it for, like a search run per interest.
    pub interests: Vec<String>,
}

/// The noise rules, read once per run from settings.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub blocked_domains: Vec<String>,
    pub blocked_words: Vec<String>,
    pub hn_min_points: i64,
}

impl Rules {
    pub fn load(c: &Connection) -> rusqlite::Result<Self> {
        Ok(Self {
            blocked_domains: settings::words(c, "noise.blocked_domains")?
                .into_iter()
                .map(|d| d.trim_start_matches("www.").to_ascii_lowercase())
                .collect(),
            blocked_words: settings::words(c, "noise.blocked_words")?,
            hn_min_points: settings::int(c, "noise.hn_min_points")?,
        })
    }

    /// Why `f` is noise, or `None` when it's kept.
    fn drops(&self, f: &Found) -> Option<&'static str> {
        if let Some(host) = canon::host(&f.link) {
            if self
                .blocked_domains
                .iter()
                .any(|d| host == *d || host.ends_with(&format!(".{d}")))
            {
                return Some("blocked site");
            }
        }
        if self
            .blocked_words
            .iter()
            .any(|w| mentions(&f.title, w) || mentions(&f.text, w))
        {
            return Some("blocked word");
        }
        if f.points.is_some_and(|p| p < self.hn_min_points) {
            return Some("too few points");
        }
        None
    }
}

/// Whether `text` mentions `term` as whole words, ignoring case: "rust"
/// matches "Rust 2024" but not "trust".
pub fn mentions(text: &str, term: &str) -> bool {
    let term = term.trim().to_lowercase();
    if term.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut from = 0;
    while let Some(i) = text[from..].find(&term) {
        let start = from + i;
        let end = start + term.len();
        if edge(text[..start].chars().next_back()) && edge(text[end..].chars().next()) {
            return true;
        }
        from = start + term.chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// An active interest and the words that file an item under it: its watch
/// terms, or its name when it has none.
#[derive(Clone, Debug)]
pub struct Matcher {
    pub interest: String,
    pub terms: Vec<String>,
}

pub fn matchers(c: &Connection) -> rusqlite::Result<Vec<Matcher>> {
    let ids: Vec<(String, String)> = c
        .prepare("SELECT id, name FROM interests WHERE gone = 0 AND state = 'active'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    ids.into_iter()
        .map(|(id, name)| {
            let mut terms = crate::watch::get(c, &id)?;
            if terms.is_empty() {
                terms.push(name);
            }
            Ok(Matcher {
                interest: id,
                terms,
            })
        })
        .collect()
}

/// What a store did, for the source's status line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    pub new: usize,
    pub seen: usize,
    pub dropped: usize,
}

/// Where found items came from.
pub struct From<'a> {
    pub source_id: Option<i64>,
    pub kind: &'a str,
    /// The interest the source is tied to, if any.
    pub interest: Option<&'a str>,
    /// Drop items that fit no interest.
    pub only_matching: bool,
}

/// Stores what a source found. An item found again keeps its first
/// details, takes the higher points count, and gains any new interests.
pub fn store(
    c: &mut Connection,
    from: &From<'_>,
    found: Vec<Found>,
    rules: &Rules,
    now: i64,
) -> anyhow::Result<Stored> {
    let matchers = matchers(c)?;
    let active = |id: &str| matchers.iter().any(|m| m.interest == id);
    let tx = c.transaction()?;
    let mut out = Stored::default();
    for f in found {
        let title = f.title.trim();
        let Some(url) = canon::canonical(&f.link) else {
            out.dropped += 1;
            continue;
        };
        if title.is_empty() || rules.drops(&f).is_some() {
            out.dropped += 1;
            continue;
        }
        // Interests: the source's own, the ones it searched for, and the
        // ones whose words it mentions.
        let mut fits: Vec<(String, Vec<String>)> = Vec::new();
        for id in from
            .interest
            .into_iter()
            .chain(f.interests.iter().map(String::as_str))
        {
            if active(id) && !fits.iter().any(|(i, _)| i == id) {
                fits.push((id.to_owned(), Vec::new()));
            }
        }
        for m in &matchers {
            let hit: Vec<String> = m
                .terms
                .iter()
                .filter(|t| mentions(title, t) || mentions(&f.text, t))
                .cloned()
                .collect();
            if hit.is_empty() {
                continue;
            }
            match fits.iter_mut().find(|(i, _)| *i == m.interest) {
                Some((_, terms)) => terms.extend(hit),
                None => fits.push((m.interest.clone(), hit)),
            }
        }
        if from.only_matching && fits.is_empty() {
            out.dropped += 1;
            continue;
        }

        let existing: Option<i64> = tx
            .query_row("SELECT id FROM items WHERE url = ?1", [&url], |r| r.get(0))
            .optional()?;
        let id = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE items SET
                         points = CASE WHEN ?2 IS NULL THEN points
                                       ELSE max(coalesce(points, 0), ?2) END,
                         comments_url = CASE comments_url WHEN '' THEN ?3 ELSE comments_url END,
                         thumbnail = CASE thumbnail WHEN '' THEN ?4 ELSE thumbnail END
                     WHERE id = ?1",
                    params![id, f.points, f.comments_url, f.thumbnail],
                )?;
                out.seen += 1;
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO items (url, link, title, text, author, thumbnail, kind,
                         points, comments_url, source_id, published_at, found_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        url,
                        f.link.trim(),
                        title,
                        f.text.trim(),
                        f.author.trim(),
                        f.thumbnail.trim(),
                        from.kind,
                        f.points,
                        f.comments_url,
                        from.source_id,
                        f.published_at,
                        now
                    ],
                )?;
                out.new += 1;
                tx.last_insert_rowid()
            }
        };
        for (interest, terms) in fits {
            tx.execute(
                "INSERT INTO item_interests (item_id, interest_id, matched) VALUES (?1, ?2, ?3)
                 ON CONFLICT (item_id, interest_id) DO UPDATE SET matched = (
                     SELECT json_group_array(value) FROM (
                         SELECT DISTINCT value FROM (
                             SELECT value FROM json_each(item_interests.matched)
                             UNION ALL SELECT value FROM json_each(excluded.matched))))",
                params![id, interest, json!(terms).to_string()],
            )?;
        }
    }
    tx.commit()?;
    Ok(out)
}

/// Which items to list.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Only items filed under this interest.
    pub interest: Option<String>,
    /// `unscored` (filed somewhere and not yet scored there), `unread`,
    /// `saved`, `hidden` or `all`. Hidden items show only under `hidden`.
    pub state: String,
    /// Only items found by these kinds of source.
    pub kinds: Vec<String>,
    /// Only items with an id below this, for paging back.
    pub before: Option<i64>,
    /// Only items found at or after this time (ms).
    pub since: Option<i64>,
    pub limit: i64,
}

pub const STATES: &[&str] = &["unscored", "unread", "saved", "hidden", "all"];

/// Items as tools and the app show them, newest first, with the interests
/// each is filed under and how it was scored there.
pub fn list(c: &Connection, q: &Query) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut sql = String::from("SELECT id FROM items i WHERE 1 = 1");
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    // Adds `v` as the next numbered parameter where `part` has `?`.
    fn arg(
        args: &mut Vec<rusqlite::types::Value>,
        v: rusqlite::types::Value,
        part: &str,
        sql: &mut String,
    ) {
        args.push(v);
        sql.push_str(&part.replace('?', &format!("?{}", args.len())));
    }
    match q.state.as_str() {
        "hidden" => sql.push_str(" AND hidden_at IS NOT NULL"),
        "saved" => sql.push_str(" AND hidden_at IS NULL AND saved_at IS NOT NULL"),
        "unread" => sql.push_str(" AND hidden_at IS NULL AND read_at IS NULL"),
        "unscored" => {
            sql.push_str(" AND hidden_at IS NULL");
            match &q.interest {
                Some(_) => {}
                None => sql.push_str(
                    " AND EXISTS (SELECT 1 FROM item_interests x WHERE x.item_id = i.id
                       AND x.score IS NULL)",
                ),
            }
        }
        _ => sql.push_str(" AND hidden_at IS NULL"),
    }
    if let Some(interest) = &q.interest {
        let scored = if q.state == "unscored" {
            " AND x.score IS NULL"
        } else {
            ""
        };
        arg(
            &mut args,
            interest.clone().into(),
            &format!(
                " AND EXISTS (SELECT 1 FROM item_interests x WHERE x.item_id = i.id
                   AND x.interest_id = ?{scored})"
            ),
            &mut sql,
        );
    }
    if !q.kinds.is_empty() {
        let mut parts = Vec::new();
        for k in &q.kinds {
            args.push(k.clone().into());
            parts.push(format!("?{}", args.len()));
        }
        sql.push_str(&format!(" AND kind IN ({})", parts.join(", ")));
    }
    if let Some(before) = q.before {
        arg(&mut args, before.into(), " AND id < ?", &mut sql);
    }
    if let Some(since) = q.since {
        arg(&mut args, since.into(), " AND found_at >= ?", &mut sql);
    }
    arg(
        &mut args,
        q.limit.clamp(1, 500).into(),
        " ORDER BY id DESC LIMIT ?",
        &mut sql,
    );
    let ids: Vec<i64> = c
        .prepare(&sql)?
        .query_map(rusqlite::params_from_iter(args), |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter()
        .filter_map(|id| get(c, id).transpose())
        .collect()
}

/// One item in full, or `None`.
pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<serde_json::Value>> {
    let item = c
        .query_row(
            "SELECT id, url, link, title, text, author, thumbnail, kind, points, comments_url,
                    published_at, found_at, read_at, saved_at, hidden_at, feedback
             FROM items WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "url": r.get::<_, String>(1)?,
                    "link": r.get::<_, String>(2)?,
                    "title": r.get::<_, String>(3)?,
                    "text": r.get::<_, String>(4)?,
                    "author": r.get::<_, String>(5)?,
                    "thumbnail": r.get::<_, String>(6)?,
                    "kind": r.get::<_, String>(7)?,
                    "points": r.get::<_, Option<i64>>(8)?,
                    "comments_url": r.get::<_, String>(9)?,
                    "published_at": r.get::<_, Option<i64>>(10)?,
                    "found_at": r.get::<_, i64>(11)?,
                    "read": r.get::<_, Option<i64>>(12)?.is_some(),
                    "saved": r.get::<_, Option<i64>>(13)?.is_some(),
                    "hidden": r.get::<_, Option<i64>>(14)?.is_some(),
                    "feedback": r.get::<_, i64>(15)?,
                }))
            },
        )
        .optional()?;
    let Some(mut item) = item else {
        return Ok(None);
    };
    let filed: Vec<serde_json::Value> = c
        .prepare_cached(
            "SELECT ii.interest_id, n.name, ii.matched, ii.score, ii.summary, ii.why,
                    ii.scored_by, ii.scored_at
             FROM item_interests ii JOIN interests n ON n.id = ii.interest_id
             WHERE ii.item_id = ?1 AND n.gone = 0 ORDER BY n.position, n.name",
        )?
        .query_map([id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "matched": serde_json::from_str::<serde_json::Value>(&r.get::<_, String>(2)?)
                    .unwrap_or(json!([])),
                "score": r.get::<_, Option<f64>>(3)?,
                "summary": r.get::<_, Option<String>>(4)?,
                "why": r.get::<_, Option<String>>(5)?,
                "scored_by": r.get::<_, Option<String>>(6)?,
                "scored_at": r.get::<_, Option<i64>>(7)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    item["interests"] = json!(filed);
    Ok(Some(item))
}

/// Titles you gave a thumbs up or down to, newest first, per interest: what
/// a scorer learns your taste from.
pub fn feedback_examples(
    c: &Connection,
    interest: &str,
    per_side: i64,
) -> rusqlite::Result<serde_json::Value> {
    let side = |sign: i64| -> rusqlite::Result<Vec<String>> {
        c.prepare_cached(
            "SELECT i.title FROM items i JOIN item_interests ii ON ii.item_id = i.id
             WHERE ii.interest_id = ?1 AND i.feedback = ?2 ORDER BY i.id DESC LIMIT ?3",
        )?
        .query_map(params![interest, sign, per_side], |r| r.get(0))?
        .collect()
    };
    Ok(json!({ "liked": side(1)?, "disliked": side(-1)? }))
}

/// Deletes items older than `items.keep_days` that you didn't save.
pub fn prune(c: &Connection, now: i64) -> rusqlite::Result<usize> {
    let days = settings::int(c, "items.keep_days")?;
    if days <= 0 {
        return Ok(0);
    }
    c.execute(
        "DELETE FROM items WHERE saved_at IS NULL AND found_at < ?1",
        [now - days * 86_400_000],
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::Db;

    /// A database with two active interests and one someday interest.
    pub(crate) async fn db_with_interests() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.call(|c| {
            for (id, name, state) in [
                ("rust", "Rust", "active"),
                ("gpu", "GPU kernels", "active"),
                ("chess", "Chess", "someday"),
            ] {
                c.execute(
                    "INSERT INTO interests (id, name, state, synced_at) VALUES (?1, ?2, ?3, 0)",
                    params![id, name, state],
                )?;
            }
            crate::watch::set(c, "gpu", &["CUDA".into(), "triton".into()])?;
            Ok(())
        })
        .await
        .unwrap();
        db
    }

    pub(crate) fn found(link: &str, title: &str) -> Found {
        Found {
            link: link.into(),
            title: title.into(),
            ..Found::default()
        }
    }

    fn rss<'a>() -> From<'a> {
        From {
            source_id: None,
            kind: "rss",
            interest: None,
            only_matching: false,
        }
    }

    #[test]
    fn words_match_whole() {
        assert!(mentions("Rust 2024 is out", "rust"));
        assert!(mentions("Why I use Rust.", "rust"));
        assert!(!mentions("In trust we", "rust"));
        assert!(mentions(
            "speculative decoding, fast",
            "Speculative Decoding"
        ));
        assert!(!mentions("anything", ""));
        assert!(mentions("ünïcode café", "café"));
    }

    #[tokio::test]
    async fn items_are_filed_merged_and_filtered() {
        let db = db_with_interests().await;
        db.call(|c| {
            c.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES
                    ('noise.blocked_domains', '\"spam.example, ads.test\"', 0),
                    ('noise.blocked_words', '\"sponsored\"', 0),
                    ('noise.hn_min_points', '10', 0)",
                [],
            )?;
            let rules = Rules::load(c)?;
            let mut hn = found("https://blog.example/cuda?utm_source=hn", "Faster CUDA");
            hn.points = Some(50);
            hn.comments_url = "https://news.ycombinator.com/item?id=1".into();
            let mut low = found("https://low.example/", "Rust, few points");
            low.points = Some(3);
            let got = store(
                c,
                &rss(),
                vec![
                    found("https://blog.example/cuda", "Faster CUDA"),
                    found("https://x.spam.example/a", "Rust spam"),
                    found("https://ok.example/b", "Sponsored: Rust"),
                    found("https://ok.example/c", "Chess openings"),
                    found("https://ok.example/d", "Rust 2024"),
                    found("ftp://nope", "Rust"),
                    low,
                ],
                &rules,
                1,
            )?;
            assert_eq!(got, Stored { new: 3, seen: 0, dropped: 4 });
            let got = store(c, &rss(), vec![hn], &rules, 2)?;
            assert_eq!(got, Stored { new: 0, seen: 1, dropped: 0 });

            let (points, comments, kind): (i64, String, String) = c.query_row(
                "SELECT points, comments_url, kind FROM items WHERE url = 'https://blog.example/cuda'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            assert_eq!((points, comments.as_str(), kind.as_str()), (50, "https://news.ycombinator.com/item?id=1", "rss"));

            let filed: Vec<(String, String, String)> = c
                .prepare(
                    "SELECT i.title, ii.interest_id, ii.matched FROM item_interests ii
                     JOIN items i ON i.id = ii.item_id ORDER BY i.title",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?;
            // Chess is someday, so its item is kept but filed nowhere.
            assert_eq!(
                filed,
                [
                    ("Faster CUDA".into(), "gpu".into(), r#"["CUDA"]"#.into()),
                    ("Rust 2024".into(), "rust".into(), r#"["Rust"]"#.into()),
                ]
            );
            Ok(())
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_source_files_under_its_interest_and_can_drop_the_rest() {
        let db = db_with_interests().await;
        db.call(|c| {
            let rules = Rules::default();
            let tied = From {
                source_id: None,
                kind: "rss",
                interest: Some("rust"),
                only_matching: true,
            };
            let mut searched = found("https://a.example/1", "Nothing in the words");
            searched.interests = vec!["gpu".into(), "chess".into()];
            let got = store(
                c,
                &tied,
                vec![searched, found("https://a.example/2", "Other")],
                &rules,
                1,
            )?;
            assert_eq!(got.new, 2);
            let picky = From {
                interest: None,
                ..tied
            };
            let got = store(
                c,
                &picky,
                vec![found("https://a.example/3", "Other")],
                &rules,
                1,
            )?;
            assert_eq!(
                got,
                Stored {
                    new: 0,
                    seen: 0,
                    dropped: 1
                }
            );
            let n: i64 = c.query_row(
                "SELECT count(*) FROM item_interests WHERE item_id =
                     (SELECT id FROM items WHERE url = 'https://a.example/1')",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(
                n, 2,
                "rust from the source, gpu from the search, not someday chess"
            );
            Ok(())
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn old_unsaved_items_are_pruned() {
        let db = db_with_interests().await;
        db.call(|c| {
            let day = 86_400_000;
            store(
                c,
                &rss(),
                vec![
                    found("https://a.example/old", "old"),
                    found("https://a.example/kept", "kept"),
                ],
                &Rules::default(),
                0,
            )?;
            store(
                c,
                &rss(),
                vec![found("https://a.example/new", "new")],
                &Rules::default(),
                100 * day,
            )?;
            c.execute("UPDATE items SET saved_at = 1 WHERE title = 'kept'", [])?;
            assert_eq!(prune(c, 100 * day)?, 1);
            c.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('items.keep_days', '0', 0)",
                [],
            )?;
            assert_eq!(prune(c, 1000 * day)?, 0);
            Ok(())
        })
        .await
        .unwrap();
    }
}
