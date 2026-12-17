//! Watch terms: the words kite looks for per interest, like "tokio" or
//! "speculative decoding". Sources search with them and the plain-rule
//! filter keeps items that mention them. They live in kite, not slate.
//!
//! `PUT /api/interests/{id}/watch-terms` with `{"terms": [...]}` replaces
//! an interest's list; `GET /api/interests` shows each list.

use axum::extract::{Path, State};
use axum::routing::put;
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::error::{ApiError, ApiResult};

/// Longest term kite takes, in characters. A term is a few words to search
/// for, not a paragraph.
const MAX_TERM: usize = 100;

/// Trims, drops empty ones and repeats (ignoring case), keeps the order.
pub fn clean(terms: Vec<String>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for t in terms {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_TERM {
            return Err(format!(
                "a watch term is a few words, at most {MAX_TERM} characters"
            ));
        }
        if !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    Ok(out)
}

/// An interest's terms, in the order you gave them.
pub fn get(c: &Connection, interest: &str) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached("SELECT term FROM watch_terms WHERE interest_id = ?1 ORDER BY position")?
        .query_map([interest], |r| r.get(0))?
        .collect()
}

/// Replaces an interest's terms. `false` when kite has no such interest.
pub fn set(c: &mut Connection, interest: &str, terms: &[String]) -> rusqlite::Result<bool> {
    let tx = c.transaction()?;
    let known = tx
        .query_row(
            "SELECT 1 FROM interests WHERE id = ?1 AND gone = 0",
            [interest],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !known {
        return Ok(false);
    }
    tx.execute("DELETE FROM watch_terms WHERE interest_id = ?1", [interest])?;
    for (i, term) in terms.iter().enumerate() {
        tx.execute(
            "INSERT INTO watch_terms (interest_id, term, position) VALUES (?1, ?2, ?3)",
            params![interest, term, i as i64],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/interests/{id}/watch-terms", put(put_terms))
}

#[derive(Deserialize)]
struct Terms {
    terms: Vec<String>,
}

async fn put_terms(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Terms>,
) -> ApiResult<Json<Value>> {
    let terms = clean(body.terms).map_err(ApiError::BadRequest)?;
    let saved = state
        .db
        .call(move |c| {
            if !set(c, &id, &terms)? {
                return Ok(None);
            }
            Ok(Some(json!({ "id": id, "watch_terms": get(c, &id)? })))
        })
        .await?;
    saved.map(Json).ok_or_else(|| {
        ApiError::NotFound("kite has no such interest; sync from slate first".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TestApp;
    use axum::http::{Method, StatusCode};

    #[test]
    fn terms_are_cleaned() {
        let t = |v: &[&str]| clean(v.iter().map(|s| s.to_string()).collect());
        assert_eq!(
            t(&["  tokio ", "", "Speculative   decoding", "TOKIO", "axum"]).unwrap(),
            ["tokio", "Speculative decoding", "axum"]
        );
        assert!(t(&[&"x".repeat(MAX_TERM + 1)]).is_err());
        assert_eq!(t(&[]).unwrap(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn an_interest_keeps_its_terms() {
        let app = TestApp::new().await;
        app.state_db(|c| {
            crate::slate::store(
                c,
                &[crate::slate::Interest {
                    id: "i1".into(),
                    name: "Rust".into(),
                    why: String::new(),
                    notes: String::new(),
                    state: "active".into(),
                    spaces: vec![],
                    position: String::new(),
                }],
                1,
            )
            .unwrap();
        })
        .await;
        let put = |id: &'static str, terms: Value| {
            let app = &app;
            async move {
                app.request(
                    Method::PUT,
                    &format!("/api/interests/{id}/watch-terms"),
                    Some(json!({ "terms": terms })),
                )
                .await
            }
        };
        let (status, body) = put("i1", json!(["tokio", " axum ", "Tokio"])).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["watch_terms"], json!(["tokio", "axum"]));
        let (_, body) = app.get("/api/interests").await;
        assert_eq!(
            body["interests"][0]["watch_terms"],
            json!(["tokio", "axum"])
        );

        let (status, _) = put("i1", json!([])).await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = app.get("/api/interests").await;
        assert_eq!(body["interests"][0]["watch_terms"], json!([]));

        let (status, _) = put("nope", json!(["x"])).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = put("i1", json!(["x".repeat(MAX_TERM + 1)])).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
