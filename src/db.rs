//! SQLite storage: opening the database, pragmas and schema migrations.
//!
//! kite keeps one connection behind a mutex, like slate. It's a single-user
//! server and SQLite answers in microseconds, so a pool would only add
//! moving parts.
//! Blocking work runs on tokio's blocking pool through [`Db::call`].

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, bail};
use rusqlite::Connection;

/// Schema migrations, applied in order. Index `i` moves the database from
/// `user_version = i` to `i + 1`. Never edit a migration that has shipped;
/// add a new one.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_settings.sql"),
    include_str!("../migrations/002_interests.sql"),
    include_str!("../migrations/003_watch_terms.sql"),
    include_str!("../migrations/004_sources_items.sql"),
    include_str!("../migrations/005_api_calls.sql"),
    include_str!("../migrations/006_ideas.sql"),
    include_str!("../migrations/007_jobs.sql"),
    include_str!("../migrations/008_kite_reads_slate_only.sql"),
    include_str!("../migrations/009_interest_toggles.sql"),
    include_str!("../migrations/010_kite_keeps_its_own_interests.sql"),
    include_str!("../migrations/011_interest_rank.sql"),
    include_str!("../migrations/012_sources_feed_interests.sql"),
    include_str!("../migrations/013_source_cursor.sql"),
    include_str!("../migrations/014_analysis_batches.sql"),
    include_str!("../migrations/015_analysis_settings.sql"),
    include_str!("../migrations/016_no_watch_terms.sql"),
    include_str!("../migrations/017_ideas_by.sql"),
    include_str!("../migrations/018_http_private_addresses.sql"),
];

/// Handle to the database, cheap to clone.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// Opens (or creates) the database at `path` and migrates it.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;
        Self::init(conn)
    }

    /// Opens a private in-memory database, for tests.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> anyhow::Result<Self> {
        // WAL lets reads run alongside a write and survives power loss well.
        // NORMAL sync is safe under WAL and much kinder to an SD card.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Runs `f` with the connection on the blocking thread pool.
    pub async fn call<T, F>(&self, f: F) -> anyhow::Result<T>
    where
        F: FnOnce(&mut Connection) -> anyhow::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut guard)
        })
        .await?
    }
}

/// Current schema version stored in the database.
pub fn schema_version(conn: &Connection) -> rusqlite::Result<usize> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
}

fn migrate(conn: &mut Connection) -> anyhow::Result<()> {
    run_migrations(conn, MIGRATIONS)
}

fn run_migrations(conn: &mut Connection, migrations: &[&str]) -> anyhow::Result<()> {
    let current = schema_version(conn)?;
    if current > migrations.len() {
        bail!(
            "database schema is version {current}, newer than this kite binary knows ({}); \
             upgrade kite",
            migrations.len()
        );
    }
    for (i, sql) in migrations.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)
            .with_context(|| format!("applying migration {}", i + 1))?;
        tx.pragma_update(None, "user_version", i + 1)?;
        tx.commit()?;
        tracing::info!(version = i + 1, "applied migration");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: &[&str] = &["CREATE TABLE a (x INTEGER);", "CREATE TABLE b (y INTEGER);"];

    #[test]
    fn migrations_apply_once_in_order() {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn, &TEST[..1]).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 1);
        run_migrations(&mut conn, TEST).unwrap();
        run_migrations(&mut conn, TEST).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 2);
        conn.execute("INSERT INTO b (y) VALUES (1)", []).unwrap();
    }

    #[test]
    fn failed_migration_rolls_back() {
        let mut conn = Connection::open_in_memory().unwrap();
        let bad = &["CREATE TABLE a (x INTEGER);", "CREATE TABLE c (; nope"];
        assert!(run_migrations(&mut conn, bad).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 1);
    }

    #[test]
    fn refuses_newer_database() {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn, TEST).unwrap();
        let err = run_migrations(&mut conn, &TEST[..1]).unwrap_err();
        assert!(err.to_string().contains("newer"));
    }

    #[test]
    fn file_database_uses_wal() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("kite.db")).unwrap();
        let mode: String = db
            .conn
            .lock()
            .unwrap()
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }

    #[test]
    fn real_migrations_apply() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len());
    }

    #[test]
    fn slate_write_settings_go_and_a_lone_write_token_is_kept() {
        let value = |c: &Connection, k: &str| -> Option<String> {
            c.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| {
                r.get(0)
            })
            .ok()
        };
        let with = |rows: &str| {
            let mut conn = Connection::open_in_memory().unwrap();
            run_migrations(&mut conn, &MIGRATIONS[..7]).unwrap();
            conn.execute_batch(&format!("INSERT INTO settings VALUES {rows};"))
                .unwrap();
            run_migrations(&mut conn, &MIGRATIONS[..8]).unwrap();
            conn
        };
        let c = with(
            r#"('slate.token', '"r"', 1), ('slate.write_token', '"rw"', 2), ('slate.ideas_space', '"PER"', 3)"#,
        );
        assert_eq!(value(&c, "slate.token").as_deref(), Some(r#""r""#));
        assert_eq!(value(&c, "slate.write_token"), None);
        assert_eq!(value(&c, "slate.ideas_space"), None);
        let c = with(r#"('slate.write_token', '"rw"', 2)"#);
        assert_eq!(value(&c, "slate.token").as_deref(), Some(r#""rw""#));
    }

    #[test]
    fn scoring_settings_keep_their_values_as_analysis_settings() {
        let mut c = Connection::open_in_memory().unwrap();
        run_migrations(&mut c, &MIGRATIONS[..14]).unwrap();
        c.execute_batch(
            r#"INSERT INTO settings VALUES ('scoring.model', '"m"', 1),
                   ('scoring.items_per_request', '5', 1), ('scoring.mode', '"mcp"', 1);"#,
        )
        .unwrap();
        run_migrations(&mut c, &MIGRATIONS[..15]).unwrap();
        let rows: Vec<(String, String)> = c
            .prepare("SELECT key, value FROM settings ORDER BY key")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let rows: Vec<(&str, &str)> = rows.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            rows,
            [
                ("analysis.batch_size", "5"),
                ("analysis.model", r#""m""#),
                ("scoring.mode", r#""mcp""#)
            ]
        );
    }

    #[test]
    fn the_scoring_mode_becomes_who_makes_ideas() {
        for (old, new) in [("endpoint", "api"), ("mcp", "agent"), ("off", "off")] {
            let mut c = Connection::open_in_memory().unwrap();
            run_migrations(&mut c, &MIGRATIONS[..16]).unwrap();
            c.execute(
                "INSERT INTO settings VALUES ('scoring.mode', ?1, 1)",
                [format!("\"{old}\"")],
            )
            .unwrap();
            run_migrations(&mut c, &MIGRATIONS[..17]).unwrap();
            let rows: Vec<(String, String)> = c
                .prepare("SELECT key, value FROM settings")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(rows, [("ideas.by".to_owned(), format!("\"{new}\""))]);
        }
    }

    #[test]
    fn slate_goes_and_its_interests_stay_as_kites_own() {
        let mut c = Connection::open_in_memory().unwrap();
        run_migrations(&mut c, &MIGRATIONS[..9]).unwrap();
        c.execute_batch(
            r#"INSERT INTO settings VALUES ('slate.url', '"https://s"', 1), ('slate.token', '"t"', 1),
                   ('scoring.mode', '"off"', 1);
               INSERT INTO interests (id, name, why, notes, state, synced_at, origin, enabled) VALUES
                   ('a', 'Rust', 'I write it', 'Mostly async', 'active', 1, 'slate', 1),
                   ('b', 'Bread', '', 'Sourdough', 'archived', 1, 'slate', 0),
                   ('c', 'Go', 'Work', '', 'active', 1, 'kite', 1);
               INSERT INTO slate_sync VALUES (1, 1, 1, 'ok');"#,
        )
        .unwrap();
        run_migrations(&mut c, &MIGRATIONS[..10]).unwrap();
        let keys: Vec<String> = c
            .prepare("SELECT key FROM settings ORDER BY key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(keys, ["scoring.mode"]);
        let rows: Vec<(String, String, bool)> = c
            .prepare("SELECT name, why, enabled FROM interests ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                ("Rust".into(), "I write it\n\nMostly async".into(), true),
                ("Bread".into(), "Sourdough".into(), false),
                ("Go".into(), "Work".into(), true),
            ]
        );
        let sync: Option<String> = c
            .query_row(
                "SELECT name FROM sqlite_master WHERE name = 'slate_sync'",
                [],
                |r| r.get(0),
            )
            .ok();
        assert_eq!(sync, None);
    }

    #[test]
    fn interests_are_ranked_in_the_order_kite_showed_them() {
        let mut c = Connection::open_in_memory().unwrap();
        run_migrations(&mut c, &MIGRATIONS[..10]).unwrap();
        c.execute_batch(
            "INSERT INTO interests (id, name, position, gone) VALUES
                 ('a', 'Zig', 'b', 0), ('b', 'Rust', 'a', 0), ('c', 'Bread', '', 0),
                 ('d', 'Apple', '', 0), ('e', 'Old', 'a', 1);",
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let names: Vec<String> = c
            .prepare("SELECT name FROM interests ORDER BY rank")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(names, ["Rust", "Zig", "Apple", "Bread", "Old"]);
    }

    #[test]
    fn sources_feed_interests_and_searches_take_their_terms() {
        let mut c = Connection::open_in_memory().unwrap();
        run_migrations(&mut c, &MIGRATIONS[..11]).unwrap();
        c.execute_batch(
            r#"INSERT INTO interests (id, name, enabled) VALUES
                   ('gpu', 'GPU kernels', 1), ('rust', 'Rust', 1), ('chess', 'Chess', 0);
               INSERT INTO watch_terms (interest_id, term, position) VALUES
                   ('gpu', 'CUDA', 0), ('gpu', 'triton', 1);
               INSERT INTO sources (id, kind, name, config, interest_id, every_minutes, created_at) VALUES
                   (1, 'rss', 'Blog', '{"url":"https://b/feed"}', NULL, 60, 1),
                   (2, 'hn_search', 'HN', '{}', NULL, 60, 1),
                   (3, 'youtube_search', 'YT', '{}', 'gpu', 60, 1);"#,
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let rows: Vec<(i64, bool, String)> = c
            .prepare("SELECT id, all_interests, config FROM sources ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                (1, true, r#"{"url":"https://b/feed"}"#.into()),
                (2, true, r#"{"queries":["CUDA","triton","Rust"]}"#.into()),
                (3, false, r#"{"queries":["CUDA","triton"]}"#.into()),
            ]
        );
        let fed: Vec<(i64, String)> = c
            .prepare("SELECT source_id, interest_id FROM source_interests")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(fed, [(3, "gpu".into())]);
    }

    #[tokio::test]
    async fn call_runs_on_blocking_pool() {
        let db = Db::open_in_memory().unwrap();
        let one: i64 = db
            .call(|c| Ok(c.query_row("SELECT 1", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(one, 1);
    }
}
