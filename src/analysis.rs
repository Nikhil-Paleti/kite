//! Analysis: each item is analyzed once for every interest it's filed
//! under, by kite's own run through an API or by an agent over MCP. Both
//! take work the same way: a batch of waiting items, newest first, that
//! nobody else gets while the batch holds them. Saving a batch's analyses
//! lets it go; items it didn't analyze go back to the queue, and so does
//! every item of a batch that runs out (`analysis.lease_minutes`).
//!
//! An item is *waiting* while some interest that's on has no score for it,
//! *taken* while a batch holds it, and *analyzed* otherwise. "Analyze
//! again" clears its scores so it waits once more.
//!
//! `GET /api/analysis` counts them; `POST /api/items/{id}/analyze-again`
//! sends one back.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::items;
use crate::{AppState, now_ms, settings};

/// An item's rows that still need a score: under interests that are on.
const WAITING_ROWS: &str = "SELECT 1 FROM item_interests x
    JOIN interests n ON n.id = x.interest_id AND n.enabled = 1 AND n.gone = 0
    WHERE x.item_id = i.id AND x.score IS NULL";

/// Whether a batch holds item `i` now (`?1` is the time).
const TAKEN: &str =
    "i.batch_id IS NOT NULL AND (SELECT until FROM batches b WHERE b.id = i.batch_id) > ?1";

/// One analysis of an item under an interest: a score from 0 (not worth
/// your time) to 10 (drop everything), a line on why, and optionally a
/// short summary of the item.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Analysis {
    pub item: i64,
    pub interest: String,
    pub score: f64,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub summary: String,
}

/// Takes up to `size` waiting items, newest first, for `by`, and returns
/// the batch: its id, when it runs out, and each item with the interests
/// to analyze it for (name and why it matters). An empty batch takes
/// nothing.
pub fn take(c: &mut Connection, by: &str, size: i64, now: i64) -> anyhow::Result<Value> {
    let lease = settings::int(c, "analysis.lease_minutes")?.max(1);
    let tx = c.transaction()?;
    let ids: Vec<i64> = tx
        .prepare(&format!(
            "SELECT i.id FROM items i
             WHERE i.hidden_at IS NULL AND EXISTS ({WAITING_ROWS}) AND NOT ({TAKEN})
             ORDER BY i.found_at DESC, i.id DESC LIMIT ?2"
        ))?
        .query_map(params![now, size.max(0)], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if ids.is_empty() {
        return Ok(json!({ "batch": null, "items": [] }));
    }
    let until = now + lease * 60_000;
    tx.execute(
        "INSERT INTO batches (taken_by, taken_at, until) VALUES (?1, ?2, ?3)",
        params![by, now, until],
    )?;
    let batch = tx.last_insert_rowid();
    let mut out = Vec::new();
    for id in ids {
        tx.execute(
            "UPDATE items SET batch_id = ?2 WHERE id = ?1",
            params![id, batch],
        )?;
        out.push(for_analysis(&tx, id)?);
    }
    tx.commit()?;
    Ok(json!({ "batch": batch, "until": until, "items": out }))
}

/// An item as an analyzer sees it, with the interests still to analyze it
/// for.
fn for_analysis(c: &Connection, id: i64) -> rusqlite::Result<Value> {
    let item = items::get(c, id)?.unwrap_or_default();
    let interests: Vec<Value> = c
        .prepare_cached(
            "SELECT n.id, n.name, n.why FROM item_interests x
             JOIN interests n ON n.id = x.interest_id AND n.enabled = 1 AND n.gone = 0
             WHERE x.item_id = ?1 AND x.score IS NULL ORDER BY n.rank, n.name",
        )?
        .query_map([id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "why": r.get::<_, String>(2)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(json!({
        "id": id,
        "title": item["title"],
        "link": item["link"],
        "site": crate::canon::host(item["link"].as_str().unwrap_or_default()),
        "source": item["kind"],
        "author": item["author"],
        "points": item["points"],
        "text": item["text"],
        "interests": interests,
    }))
}

/// Saves a batch's analyses, all or none, and lets the batch go: items it
/// didn't analyze go back to the queue. Each analysis must be for an item
/// in the batch and an interest it's filed under. `by` is who analyzed:
/// an agent's name or the model. Returns how many it saved.
pub fn save(
    c: &mut Connection,
    batch: i64,
    analyses: &[Analysis],
    by: &str,
    now: i64,
) -> anyhow::Result<usize> {
    let tx = c.transaction()?;
    let held: Option<i64> = tx
        .query_row("SELECT until FROM batches WHERE id = ?1", [batch], |r| {
            r.get(0)
        })
        .optional()?;
    match held {
        None => anyhow::bail!("kite has no batch {batch}"),
        Some(until) if until <= now => {
            anyhow::bail!(
                "batch {batch} ran out and its items went back to the queue; take a new batch"
            )
        }
        Some(_) => {}
    }
    for (n, a) in analyses.iter().enumerate() {
        let at = |m: &str| anyhow::anyhow!("analysis {}: {m}", n + 1);
        if !(0.0..=10.0).contains(&a.score) {
            return Err(at("score goes from 0 to 10"));
        }
        if a.why.chars().count() > items::SCORE_TEXT_MAX
            || a.summary.chars().count() > items::SCORE_TEXT_MAX
        {
            return Err(at(&format!(
                "why and summary hold {} characters at most",
                items::SCORE_TEXT_MAX
            )));
        }
        let in_batch = tx
            .query_row(
                "SELECT 1 FROM items WHERE id = ?1 AND batch_id = ?2",
                params![a.item, batch],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !in_batch {
            return Err(at(&format!("item {} isn't in batch {batch}", a.item)));
        }
        let changed = tx.execute(
            "UPDATE item_interests SET score = ?3, why = ?4, summary = ?5, scored_by = ?6,
                 scored_at = ?7
             WHERE item_id = ?1 AND interest_id = ?2",
            params![
                a.item,
                a.interest,
                a.score,
                a.why.trim(),
                a.summary.trim(),
                by,
                now
            ],
        )?;
        if changed == 0 {
            return Err(at(&format!(
                "item {} isn't filed under interest {:?}",
                a.item, a.interest
            )));
        }
    }
    tx.execute(
        "UPDATE items SET batch_id = NULL WHERE batch_id = ?1",
        [batch],
    )?;
    tx.execute("DELETE FROM batches WHERE id = ?1", [batch])?;
    tx.commit()?;
    Ok(analyses.len())
}

/// Lets a batch go without saving anything: its items go back to the
/// queue.
pub fn release(c: &Connection, batch: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE items SET batch_id = NULL WHERE batch_id = ?1",
        [batch],
    )?;
    c.execute("DELETE FROM batches WHERE id = ?1", [batch])?;
    Ok(())
}

/// Sends an item back to be analyzed again: its scores go, and so does
/// any batch's hold on it. `false` when there's no such item.
pub fn again(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    let n = c.execute("UPDATE items SET batch_id = NULL WHERE id = ?1", [id])?;
    c.execute(
        "UPDATE item_interests SET score = NULL, why = NULL, summary = NULL, scored_by = NULL,
             scored_at = NULL
         WHERE item_id = ?1",
        [id],
    )?;
    Ok(n > 0)
}

/// How many items wait, how many batches hold, and how many are analyzed.
pub fn counts(c: &Connection, now: i64) -> rusqlite::Result<Value> {
    let count = |filter: &str| -> rusqlite::Result<i64> {
        c.query_row(
            &format!("SELECT count(*) FROM items i WHERE i.hidden_at IS NULL AND {filter}"),
            [now],
            |r| r.get(0),
        )
    };
    Ok(json!({
        "waiting": count(&format!("EXISTS ({WAITING_ROWS}) AND NOT ({TAKEN})"))?,
        "taken": count(&format!("EXISTS ({WAITING_ROWS}) AND ({TAKEN})"))?,
        "analyzed": count(&format!(
            "?1 = ?1 AND NOT EXISTS ({WAITING_ROWS})
             AND EXISTS (SELECT 1 FROM item_interests x WHERE x.item_id = i.id)"
        ))?,
    }))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/analysis", get(show))
        .route("/api/items/{id}/analyze-again", post(analyze_again))
}

/// The counts, and how kite's own analysis through an API stands.
pub async fn show(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(status_now(&state).await?))
}

/// How many items wait, are taken or are analyzed, and how kite's own
/// analysis through an API stands.
pub async fn status_now(state: &AppState) -> ApiResult<Value> {
    Ok(state
        .db
        .call(|c| {
            let mut body = counts(c, now_ms())?;
            body["api"] = crate::analyzer::status(c)?;
            Ok(body)
        })
        .await?)
}

async fn analyze_again(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    Ok(Json(analyze_item_again(&state, id).await?))
}

/// Puts an item back in the queue to be analyzed again, and returns it.
pub async fn analyze_item_again(state: &AppState, id: i64) -> ApiResult<Value> {
    let item = state
        .db
        .call(move |c| {
            if !again(c, id)? {
                return Ok(None);
            }
            Ok(items::get(c, id)?)
        })
        .await?;
    item.ok_or_else(|| ApiError::NotFound("no such item".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    async fn app() -> TestApp {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, why, rank) VALUES
                    ('rust', 'Rust', 'I write it daily', 1), ('gpu', 'GPU', 'Work', 2),
                    ('off', 'Off', '', 3);
                 UPDATE interests SET enabled = 0 WHERE id = 'off';
                 INSERT INTO items (id, url, link, title, kind, found_at) VALUES
                    (1, 'u1', 'https://a.example/1', 'Old', 'rss', 1),
                    (2, 'u2', 'https://a.example/2', 'Newer', 'rss', 2),
                    (3, 'u3', 'https://a.example/3', 'Newest', 'rss', 3),
                    (4, 'u4', 'https://a.example/4', 'Only off', 'rss', 4);
                 INSERT INTO item_interests (item_id, interest_id) VALUES
                    (1, 'rust'), (2, 'rust'), (2, 'gpu'), (3, 'gpu'), (4, 'off');",
            )
            .unwrap();
        })
        .await;
        app
    }

    fn analysis(item: i64, interest: &str, score: f64) -> Analysis {
        Analysis {
            item,
            interest: interest.into(),
            score,
            why: "Because.".into(),
            summary: String::new(),
        }
    }

    #[tokio::test]
    async fn batches_are_taken_once_and_saved() {
        let app = app().await;
        app.state_db(|c| {
            let a = take(c, "agent", 2, 100).unwrap();
            let ids: Vec<i64> = a["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i["id"].as_i64().unwrap())
                .collect();
            assert_eq!(
                ids,
                [3, 2],
                "newest first; items only under an off interest wait for nothing"
            );
            assert_eq!(
                a["items"][1]["interests"],
                json!([{ "id": "rust", "name": "Rust", "why": "I write it daily" },
                       { "id": "gpu", "name": "GPU", "why": "Work" }])
            );
            let b = take(c, "api", 5, 100).unwrap();
            assert_eq!(b["items"].as_array().unwrap().len(), 1, "the rest: item 1");
            assert_eq!(take(c, "api", 5, 100).unwrap()["batch"], Value::Null);
            assert_eq!(counts(c, 100).unwrap()["taken"], 3);

            let batch = a["batch"].as_i64().unwrap();
            let err = save(c, batch, &[analysis(1, "rust", 5.0)], "agent", 101).unwrap_err();
            assert!(err.to_string().contains("isn't in batch"), "{err}");
            let err = save(c, batch, &[analysis(3, "rust", 5.0)], "agent", 101).unwrap_err();
            assert!(err.to_string().contains("isn't filed under"), "{err}");
            let err = save(c, batch, &[analysis(3, "gpu", 11.0)], "agent", 101).unwrap_err();
            assert!(err.to_string().contains("0 to 10"), "{err}");

            // Item 2 is only half done, so it goes back to the queue.
            save(
                c,
                batch,
                &[analysis(3, "gpu", 8.0), analysis(2, "gpu", 6.0)],
                "agent",
                102,
            )
            .unwrap();
            assert_eq!(
                counts(c, 102).unwrap(),
                json!({ "waiting": 1, "taken": 1, "analyzed": 2 })
            );
            let err = save(c, batch, &[], "agent", 103).unwrap_err();
            assert!(err.to_string().contains("no batch"), "{err}");
            let again = take(c, "api", 5, 103).unwrap();
            assert_eq!(again["items"][0]["id"], 2);
            assert_eq!(
                again["items"][0]["interests"],
                json!([{ "id": "rust", "name": "Rust", "why": "I write it daily" }])
            );
        })
        .await;
    }

    #[tokio::test]
    async fn a_batch_that_runs_out_goes_back_to_the_queue() {
        let app = app().await;
        app.state_db(|c| {
            let lease = 30 * 60_000;
            let a = take(c, "agent", 10, 0).unwrap();
            assert_eq!(a["until"], lease);
            assert_eq!(take(c, "api", 10, lease - 1).unwrap()["batch"], Value::Null);
            let b = take(c, "api", 10, lease).unwrap();
            assert_eq!(b["items"].as_array().unwrap().len(), 3);
            let err = save(c, a["batch"].as_i64().unwrap(), &[], "agent", lease).unwrap_err();
            assert!(err.to_string().contains("ran out"), "{err}");
        })
        .await;
    }

    #[tokio::test]
    async fn an_item_can_be_analyzed_again() {
        let app = app().await;
        app.state_db(|c| {
            let a = take(c, "agent", 1, 100).unwrap();
            save(
                c,
                a["batch"].as_i64().unwrap(),
                &[analysis(3, "gpu", 9.0)],
                "agent",
                101,
            )
            .unwrap();
        })
        .await;
        let (status, item) = app
            .request(Method::POST, "/api/items/3/analyze-again", None)
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
        assert_eq!(item["interests"][0]["score"], Value::Null);
        let (_, counts) = app.get("/api/analysis").await;
        assert_eq!(counts["waiting"], 3);
        let (status, _) = app
            .request(Method::POST, "/api/items/99/analyze-again", None)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
