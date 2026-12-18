//! How kite's background jobs last went, one row a job in `jobs`.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::now_ms;

/// Notes how a background job went.
pub fn record(c: &Connection, name: &str, ok: bool, message: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO jobs (name, last_at, ok, message) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (name) DO UPDATE SET last_at = ?2, ok = ?3, message = ?4",
        params![name, now_ms(), ok, message],
    )?;
    Ok(())
}

/// How a job last went, or null if it never ran.
pub fn last(c: &Connection, name: &str) -> rusqlite::Result<Value> {
    Ok(c.query_row(
        "SELECT last_at, ok, message FROM jobs WHERE name = ?1",
        [name],
        |r| {
            Ok(json!({
                "at": r.get::<_, i64>(0)?,
                "ok": r.get::<_, bool>(1)?,
                "message": r.get::<_, String>(2)?,
            }))
        },
    )
    .optional()?
    .unwrap_or(Value::Null))
}
