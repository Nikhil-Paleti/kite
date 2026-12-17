//! Daily allowances for paid or rationed APIs, counted per UTC day in
//! `api_calls`: YouTube searches, and items the endpoint scorer may send.

use rusqlite::{Connection, params};

pub fn utc_now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(crate::now_ms()).unwrap_or_default()
}

fn today() -> String {
    utc_now().format("%Y-%m-%d").to_string()
}

/// How much of `api`'s allowance today has used.
pub fn used(c: &Connection, api: &str) -> rusqlite::Result<i64> {
    Ok(c.query_row(
        "SELECT calls FROM api_calls WHERE api = ?1 AND day = ?2",
        params![api, today()],
        |r| r.get(0),
    )
    .unwrap_or(0))
}

/// Takes up to `want` from today's allowance of `cap` and returns how many
/// it got, from 0 to `want`.
pub fn take(c: &Connection, api: &str, want: i64, cap: i64) -> rusqlite::Result<i64> {
    let day = today();
    let got = want.min(cap - used(c, api)?).max(0);
    if got > 0 {
        c.execute(
            "INSERT INTO api_calls (api, day, calls) VALUES (?1, ?2, ?3)
             ON CONFLICT (api, day) DO UPDATE SET calls = calls + ?3",
            params![api, day, got],
        )?;
    }
    c.execute(
        "DELETE FROM api_calls WHERE api = ?1 AND day < ?2",
        params![api, day],
    )?;
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_what_is_left() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE api_calls (api TEXT, day TEXT, calls INTEGER, PRIMARY KEY (api, day))",
        )
        .unwrap();
        assert_eq!(take(&c, "x", 3, 5).unwrap(), 3);
        assert_eq!(take(&c, "x", 3, 5).unwrap(), 2);
        assert_eq!(take(&c, "x", 1, 5).unwrap(), 0);
        assert_eq!(used(&c, "x").unwrap(), 5);
        assert_eq!(used(&c, "y").unwrap(), 0);
    }
}
