//! The tools kite offers agents, and how a call reaches them.
//!
//! A tool that fails (a bad value, an item that isn't there) answers with
//! `isError` and a message the model can act on; only a call to a tool that
//! doesn't exist, or with arguments that aren't an object, is a JSON-RPC
//! error.

use serde_json::{Value, json};

use super::INVALID_PARAMS;
use crate::AppState;
use crate::auth::Caller;
use crate::items;

/// A tool failure, in words for the model.
pub struct ToolError(pub String);

impl From<anyhow::Error> for ToolError {
    fn from(e: anyhow::Error) -> Self {
        ToolError(format!("{e:#}"))
    }
}

impl From<rusqlite::Error> for ToolError {
    fn from(e: rusqlite::Error) -> Self {
        ToolError(e.to_string())
    }
}

pub type ToolResult = Result<Value, ToolError>;

/// One tool, as `tools/list` shows it.
pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// JSON Schema for the arguments.
    pub schema: fn() -> Value,
    /// Changes data: refused for read-only tokens.
    pub writes: bool,
}

/// Every tool, in the order models see them.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "list_interests",
        title: "List interests",
        description: "Lists the owner's active interests: id, name, why it matters, notes, \
        watch terms (the words kite files items under it by), how many items wait to be \
        scored, and feedback: titles the owner gave a thumbs up or down under it. Call this \
        first.",
        schema: no_args,
        writes: false,
    },
    Tool {
        name: "list_items",
        title: "List items",
        description: "Lists items newest first, each with its interests and how it was scored \
        under each. state: unscored (default: filed under an interest and not scored there \
        yet), unread, saved, hidden or all. Filter by interest id, by kind of source (rss, \
        hf_papers, hn_front, hn_search, youtube_search), or since a time in ms. limit is 50 \
        by default, 200 at most; page back with before (an item id).",
        schema: list_items_schema,
        writes: false,
    },
    Tool {
        name: "get_item",
        title: "Show an item",
        description: "Shows one item in full by its id, with every interest it's filed under.",
        schema: get_item_schema,
        writes: false,
    },
    Tool {
        name: "score_items",
        title: "Score items",
        description: "Saves scores for items under interests, all or none, up to 100 at a \
        time. Each score: item (id), interest (id), score from 0 (not worth the owner's time) \
        to 10 (drop everything), summary (two or three plain sentences on what the item says) \
        and why (one sentence on how it bears on the interest, in terms of why the owner \
        cares). Scoring an item under an interest it isn't filed under files it there. \
        Scoring again replaces the old score.",
        schema: score_items_schema,
        writes: true,
    },
    Tool {
        name: "mark_item",
        title: "Mark an item",
        description: "Marks an item read or unread, saved or not, hidden or not, or sets the \
        owner's thumbs (feedback 1 up, -1 down, 0 neither). Leave out what shouldn't \
        change. Only do this when the owner asks.",
        schema: mark_item_schema,
        writes: true,
    },
    Tool {
        name: "week_items",
        title: "Read the week",
        description: "Lists an interest's scored items from the last ideas.week_days days \
        (or days, if given), best score first, with summary, why, and whether the owner \
        saved or gave a thumbs to each. Read this before save_ideas.",
        schema: week_items_schema,
        writes: false,
    },
    Tool {
        name: "save_ideas",
        title: "Save ideas",
        description: "Saves ideas, all or none, up to 20 at a time: things the owner could \
        do, build, read or try, drawn from a week of items under one interest. Each idea: \
        interest (id), title (a short line, like a task title), body (a few sentences on \
        what and why, in terms of why the owner cares) and items (the ids it draws on). \
        Ideas stay in kite until the owner sends one to slate.",
        schema: save_ideas_schema,
        writes: true,
    },
    Tool {
        name: "list_ideas",
        title: "List ideas",
        description: "Lists ideas newest first. state: open (default), sent, dismissed or \
        all. Check the open ones before saving more, so you don't repeat one.",
        schema: list_ideas_schema,
        writes: false,
    },
    Tool {
        name: "send_idea",
        title: "Send an idea to slate",
        description: "Sends an idea to slate as a task tied to its interest. Only do this \
        when the owner asks.",
        schema: get_item_schema,
        writes: true,
    },
];

fn no_args() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn list_items_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "state": { "type": "string", "enum": items::STATES },
            "interest": { "type": "string", "description": "An interest id." },
            "kinds": { "type": "array", "items": { "type": "string" } },
            "since": { "type": "integer", "description": "Only items found since, in ms." },
            "before": { "type": "integer", "description": "Only items with an id below this." },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn get_item_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "id": { "type": "integer" } },
        "required": ["id"],
        "additionalProperties": false,
    })
}

/// The most scores one call takes.
const SCORES_PER_CALL: usize = 100;

fn score_items_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "scores": {
                "type": "array",
                "maxItems": SCORES_PER_CALL,
                "items": {
                    "type": "object",
                    "properties": {
                        "item": { "type": "integer" },
                        "interest": { "type": "string" },
                        "score": { "type": "number", "minimum": 0, "maximum": 10 },
                        "summary": { "type": "string" },
                        "why": { "type": "string" },
                    },
                    "required": ["item", "interest", "score"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["scores"],
        "additionalProperties": false,
    })
}

fn mark_item_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "integer" },
            "read": { "type": "boolean" },
            "saved": { "type": "boolean" },
            "hidden": { "type": "boolean" },
            "feedback": { "type": "integer", "enum": [-1, 0, 1] },
        },
        "required": ["id"],
        "additionalProperties": false,
    })
}

/// The most ideas one call saves.
const IDEAS_PER_CALL: usize = 20;

fn week_items_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "interest": { "type": "string" },
            "days": { "type": "integer", "minimum": 1, "maximum": 90 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "required": ["interest"],
        "additionalProperties": false,
    })
}

fn save_ideas_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ideas": {
                "type": "array",
                "maxItems": IDEAS_PER_CALL,
                "items": {
                    "type": "object",
                    "properties": {
                        "interest": { "type": "string" },
                        "title": { "type": "string", "maxLength": crate::ideas::TITLE_MAX },
                        "body": { "type": "string" },
                        "items": { "type": "array", "items": { "type": "integer" } },
                    },
                    "required": ["interest", "title"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["ideas"],
        "additionalProperties": false,
    })
}

fn list_ideas_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "state": { "type": "string", "enum": crate::ideas::STATES },
            "interest": { "type": "string" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

pub fn list() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "annotations": {
                    "title": t.title,
                    "readOnlyHint": !t.writes,
                    "destructiveHint": false,
                    "openWorldHint": t.name == "send_idea",
                },
            })
        })
        .collect()
}

/// An argument the tool's schema doesn't name, so a misspelled one isn't
/// quietly ignored.
fn unknown_argument(tool: &Tool, args: &Value) -> Option<ToolError> {
    let schema = (tool.schema)();
    let known = schema["properties"].as_object()?;
    let bad: Vec<&String> = args
        .as_object()?
        .keys()
        .filter(|k| !known.contains_key(*k))
        .collect();
    (!bad.is_empty()).then(|| {
        ToolError(format!(
            "{} takes no argument {}; it takes {}",
            tool.name,
            bad.iter()
                .map(|k| format!("{k:?}"))
                .collect::<Vec<_>>()
                .join(", "),
            if known.is_empty() {
                "none".to_owned()
            } else {
                known.keys().cloned().collect::<Vec<_>>().join(", ")
            }
        ))
    })
}

/// `tools/call`: finds the tool, checks the caller may use it, runs it.
pub async fn call(
    state: &AppState,
    caller: &Caller,
    params: &Value,
) -> Result<Value, (i64, String)> {
    let name = params["name"].as_str().unwrap_or_default();
    let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
        return Err((INVALID_PARAMS, format!("kite has no tool {name:?}")));
    };
    let args = match &params["arguments"] {
        Value::Null => json!({}),
        Value::Object(_) => params["arguments"].clone(),
        _ => return Err((INVALID_PARAMS, "arguments must be an object".into())),
    };
    let outcome = if let Some(e) = unknown_argument(tool, &args) {
        Err(e)
    } else if tool.writes && !caller.can_write() {
        Err(ToolError(
            "this token is read-only; ask the owner for a read-write one".into(),
        ))
    } else {
        run(state, caller, tool.name, args).await
    };
    Ok(match outcome {
        Ok(value) => json!({
            "content": [{ "type": "text", "text": value.to_string() }],
            "isError": false,
        }),
        Err(ToolError(message)) => json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true,
        }),
    })
}

async fn run(state: &AppState, caller: &Caller, name: &str, args: Value) -> ToolResult {
    match name {
        "score_items" => score_items(state, caller, args).await,
        "mark_item" => mark_item(state, args).await,
        "week_items" => week_items(state, args).await,
        "save_ideas" => save_ideas(state, caller, args).await,
        "list_ideas" => list_ideas(state, args).await,
        "send_idea" => send_idea(state, args).await,
        "list_interests" => list_interests(state).await,
        "list_items" => list_items(state, args).await,
        "get_item" => get_item(state, args).await,
        _ => Err(ToolError(format!("kite has no tool {name:?}"))),
    }
}

/// An optional whole-number argument.
pub fn int_arg(args: &Value, key: &str) -> Result<Option<i64>, ToolError> {
    match &args[key] {
        Value::Null => Ok(None),
        v => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| ToolError(format!("{key} takes a whole number"))),
    }
}

/// An optional text argument.
pub fn str_arg<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, ToolError> {
    match &args[key] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.as_str())),
        _ => Err(ToolError(format!("{key} takes text"))),
    }
}

async fn list_interests(state: &AppState) -> ToolResult {
    Ok(state
        .db
        .call(move |c| {
            let per_side = crate::settings::int(c, "scoring.feedback_examples")?;
            let interests: Vec<Value> = crate::slate::list(c)?
                .into_iter()
                .filter(|i| i["state"] == "active")
                .map(|mut i| {
                    let id = i["id"].as_str().unwrap_or_default().to_owned();
                    let waiting: i64 = c.query_row(
                        "SELECT count(*) FROM item_interests ii JOIN items it ON it.id = ii.item_id
                         WHERE ii.interest_id = ?1 AND ii.score IS NULL AND it.hidden_at IS NULL",
                        [&id],
                        |r| r.get(0),
                    )?;
                    i["unscored"] = json!(waiting);
                    i["feedback"] = items::feedback_examples(c, &id, per_side)?;
                    if let Some(o) = i.as_object_mut() {
                        o.remove("synced_at");
                        o.remove("spaces");
                        o.remove("state");
                    }
                    Ok(i)
                })
                .collect::<rusqlite::Result<_>>()?;
            Ok(json!({ "interests": interests }))
        })
        .await?)
}

async fn list_items(state: &AppState, args: Value) -> ToolResult {
    let state_arg = str_arg(&args, "state")?.unwrap_or("unscored").to_owned();
    if !items::STATES.contains(&state_arg.as_str()) {
        return Err(ToolError(format!(
            "state takes one of: {}",
            items::STATES.join(", ")
        )));
    }
    let kinds = match &args["kinds"] {
        Value::Null => Vec::new(),
        Value::Array(a) => a
            .iter()
            .map(|k| {
                k.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| ToolError("kinds takes a list of words".into()))
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(ToolError("kinds takes a list of words".into())),
    };
    let q = items::Query {
        interest: str_arg(&args, "interest")?.map(str::to_owned),
        state: state_arg,
        kinds,
        before: int_arg(&args, "before")?,
        since: int_arg(&args, "since")?,
        limit: int_arg(&args, "limit")?.unwrap_or(50).clamp(1, 200),
        ..items::Query::default()
    };
    let limit = q.limit;
    let found = state.db.call(move |c| Ok(items::list(c, &q)?)).await?;
    let more = found.len() as i64 == limit;
    Ok(json!({ "items": found, "more": more }))
}

async fn get_item(state: &AppState, args: Value) -> ToolResult {
    let id = int_arg(&args, "id")?.ok_or_else(|| ToolError("get_item needs id".into()))?;
    state
        .db
        .call(move |c| Ok(items::get(c, id)?))
        .await?
        .ok_or_else(|| ToolError(format!("kite has no item {id}")))
}

/// Who a score is from: the agent's name, or the person when one calls.
pub fn scorer(caller: &Caller) -> String {
    caller.agent().unwrap_or(&caller.user).to_owned()
}

async fn score_items(state: &AppState, caller: &Caller, args: Value) -> ToolResult {
    let scores: Vec<items::Score> = serde_json::from_value(args["scores"].clone())
        .map_err(|e| ToolError(format!("scores: {e}")))?;
    if scores.len() > SCORES_PER_CALL {
        return Err(ToolError(format!(
            "send {SCORES_PER_CALL} scores at most per call"
        )));
    }
    let by = scorer(caller);
    let now = crate::now_ms();
    let saved = state
        .db
        .call(move |c| items::save_scores(c, &scores, &by, now))
        .await?;
    Ok(json!({ "saved": saved }))
}

async fn mark_item(state: &AppState, mut args: Value) -> ToolResult {
    let id = int_arg(&args, "id")?.ok_or_else(|| ToolError("mark_item needs id".into()))?;
    if let Some(o) = args.as_object_mut() {
        o.remove("id");
    }
    let m: items::Mark = serde_json::from_value(args).map_err(|e| ToolError(e.to_string()))?;
    let now = crate::now_ms();
    state
        .db
        .call(move |c| items::mark(c, id, &m, now))
        .await?
        .ok_or_else(|| ToolError(format!("kite has no item {id}")))
}

async fn week_items(state: &AppState, args: Value) -> ToolResult {
    let interest = str_arg(&args, "interest")?
        .ok_or_else(|| ToolError("week_items needs interest".into()))?
        .to_owned();
    let days = int_arg(&args, "days")?;
    let limit = int_arg(&args, "limit")?.unwrap_or(50).clamp(1, 200);
    let now = crate::now_ms();
    Ok(state
        .db
        .call(move |c| {
            let days = match days {
                Some(d) => d.clamp(1, 90),
                None => crate::settings::int(c, "ideas.week_days")?,
            };
            let since = now - days * 86_400_000;
            let found = crate::ideas::week(c, &interest, since, limit)?;
            Ok(json!({ "interest": interest, "days": days, "items": found }))
        })
        .await?)
}

async fn save_ideas(state: &AppState, caller: &Caller, args: Value) -> ToolResult {
    let ideas: Vec<crate::ideas::NewIdea> = serde_json::from_value(args["ideas"].clone())
        .map_err(|e| ToolError(format!("ideas: {e}")))?;
    if ideas.len() > IDEAS_PER_CALL {
        return Err(ToolError(format!(
            "send {IDEAS_PER_CALL} ideas at most per call"
        )));
    }
    let by = scorer(caller);
    let now = crate::now_ms();
    let ids = state
        .db
        .call(move |c| crate::ideas::save(c, &ideas, &by, now))
        .await?;
    Ok(json!({ "saved": ids }))
}

async fn list_ideas(state: &AppState, args: Value) -> ToolResult {
    let which = str_arg(&args, "state")?.unwrap_or("open").to_owned();
    if !crate::ideas::STATES.contains(&which.as_str()) {
        return Err(ToolError(format!(
            "state takes one of: {}",
            crate::ideas::STATES.join(", ")
        )));
    }
    let interest = str_arg(&args, "interest")?.map(str::to_owned);
    let limit = int_arg(&args, "limit")?.unwrap_or(50).clamp(1, 200);
    Ok(state
        .db
        .call(move |c| {
            let ideas = crate::ideas::list(c, interest.as_deref(), &which, limit)?;
            Ok(json!({ "ideas": ideas }))
        })
        .await?)
}

async fn send_idea(state: &AppState, args: Value) -> ToolResult {
    let id = int_arg(&args, "id")?.ok_or_else(|| ToolError("send_idea needs id".into()))?;
    Ok(crate::ideas::send(state, id).await?)
}

#[cfg(test)]
mod tests {
    use super::super::test::tool;
    use crate::items::tests::found;
    use crate::items::{From, Rules, store};
    use crate::testutil::TestApp;
    use serde_json::json;

    pub(crate) async fn app_with_items() -> TestApp {
        let app = TestApp::new().await;
        app.state_db(|c| {
            c.execute_batch(
                "INSERT INTO interests (id, name, why, state, synced_at) VALUES
                    ('rust', 'Rust', 'I write Rust daily', 'active', 0),
                    ('gpu', 'GPU kernels', '', 'active', 0),
                    ('chess', 'Chess', '', 'someday', 0)",
            )
            .unwrap();
            crate::watch::set(c, "gpu", &["CUDA".into()]).unwrap();
            let from = From {
                source_id: None,
                kind: "rss",
                interest: None,
                only_matching: false,
            };
            store(
                c,
                &from,
                vec![
                    found("https://a.example/1", "Rust 2024 ships"),
                    found("https://a.example/2", "A CUDA trick"),
                    found("https://a.example/3", "Unrelated news"),
                ],
                &Rules::default(),
                1,
            )
            .unwrap();
            c.execute(
                "UPDATE items SET feedback = 1 WHERE title = 'Rust 2024 ships'",
                [],
            )
            .unwrap();
        })
        .await;
        app
    }

    #[tokio::test]
    async fn reads_interests_and_items() {
        let app = app_with_items().await;
        let (err, got) = tool(&app, "list_interests", json!({})).await;
        assert!(!err, "{got}");
        let interests = got["interests"].as_array().unwrap();
        assert_eq!(interests.len(), 2, "someday interests are left out");
        let rust = interests.iter().find(|i| i["id"] == "rust").unwrap();
        assert_eq!(rust["why"], "I write Rust daily");
        assert_eq!(rust["unscored"], 1);
        assert_eq!(rust["feedback"]["liked"], json!(["Rust 2024 ships"]));

        let (_, got) = tool(&app, "list_items", json!({})).await;
        let titles: Vec<&str> = got["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap())
            .collect();
        assert_eq!(
            titles,
            ["A CUDA trick", "Rust 2024 ships"],
            "unscored: filed and not scored"
        );
        let (_, got) = tool(&app, "list_items", json!({ "state": "all", "limit": 2 })).await;
        assert_eq!(got["items"].as_array().unwrap().len(), 2);
        assert_eq!(got["more"], true);
        let last = got["items"][1]["id"].as_i64().unwrap();
        let (_, got) = tool(
            &app,
            "list_items",
            json!({ "state": "all", "before": last }),
        )
        .await;
        assert_eq!(got["items"][0]["title"], "Rust 2024 ships");
        let (_, got) = tool(&app, "list_items", json!({ "interest": "gpu" })).await;
        assert_eq!(got["items"][0]["interests"][0]["matched"], json!(["CUDA"]));

        let id = got["items"][0]["id"].clone();
        let (err, got) = tool(&app, "get_item", json!({ "id": id })).await;
        assert!(!err);
        assert_eq!(got["title"], "A CUDA trick");
        let (err, got) = tool(&app, "get_item", json!({ "id": 999 })).await;
        assert!(err);
        assert_eq!(got, "kite has no item 999");
        let (err, got) = tool(&app, "list_items", json!({ "stat": "all" })).await;
        assert!(err);
        assert!(got.as_str().unwrap().contains("takes no argument \"stat\""));
    }

    #[tokio::test]
    async fn scores_and_marks_items() {
        let app = app_with_items().await;
        let (_, got) = tool(&app, "list_items", json!({ "interest": "rust" })).await;
        let id = got["items"][0]["id"].as_i64().unwrap();
        let scores = json!({ "scores": [
            { "item": id, "interest": "rust", "score": 8, "summary": "Rust 2024 is out.", "why": "You write Rust." },
            { "item": id, "interest": "gpu", "score": 1 },
        ]});
        let (err, got) = tool(&app, "score_items", scores).await;
        assert!(!err, "{got}");
        assert_eq!(got["saved"], 2);
        let (_, got) = tool(&app, "list_items", json!({ "interest": "rust" })).await;
        assert_eq!(
            got["items"].as_array().unwrap().len(),
            0,
            "nothing left to score"
        );
        let (_, got) = tool(&app, "get_item", json!({ "id": id })).await;
        let rust = got["interests"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == "rust")
            .unwrap()
            .clone();
        assert_eq!(rust["score"], 8.0);
        assert_eq!(rust["scored_by"], "dev");

        let (err, got) = tool(
            &app,
            "score_items",
            json!({ "scores": [{ "item": id, "interest": "rust", "score": 12 }] }),
        )
        .await;
        assert!(err);
        assert_eq!(got, "score 1: score goes from 0 to 10");
        let (err, _) = tool(
            &app,
            "score_items",
            json!({ "scores": [{ "item": id, "interest": "rust", "score": 1, "extra": 1 }] }),
        )
        .await;
        assert!(err);

        let (err, got) = tool(
            &app,
            "mark_item",
            json!({ "id": id, "saved": true, "feedback": -1 }),
        )
        .await;
        assert!(!err, "{got}");
        assert_eq!(
            (got["saved"].clone(), got["feedback"].clone()),
            (json!(true), json!(-1))
        );
        let (err, _) = tool(&app, "mark_item", json!({ "id": 999, "read": true })).await;
        assert!(err);
    }

    #[tokio::test]
    async fn turns_a_week_into_ideas() {
        let app = app_with_items().await;
        let (_, got) = tool(&app, "list_items", json!({ "interest": "rust" })).await;
        let id = got["items"][0]["id"].as_i64().unwrap();
        app.state_db(move |c| {
            c.execute("UPDATE items SET found_at = ?1", [crate::now_ms()])
                .unwrap();
        })
        .await;
        tool(&app, "score_items", json!({ "scores": [{ "item": id, "interest": "rust", "score": 9, "summary": "Out now." }] })).await;
        let (err, got) = tool(&app, "week_items", json!({ "interest": "rust" })).await;
        assert!(!err, "{got}");
        assert_eq!(got["days"], 7);
        assert_eq!(got["items"][0]["summary"], "Out now.");
        let idea = json!({ "ideas": [{ "interest": "rust", "title": "Move kite to the new edition", "body": "It is out.", "items": [id] }] });
        let (err, got) = tool(&app, "save_ideas", idea).await;
        assert!(!err, "{got}");
        let (_, got) = tool(&app, "list_ideas", json!({})).await;
        assert_eq!(got["ideas"][0]["title"], "Move kite to the new edition");
        assert_eq!(got["ideas"][0]["made_by"], "dev");
        let idea_id = got["ideas"][0]["id"].clone();
        let (err, got) = tool(&app, "send_idea", json!({ "id": idea_id })).await;
        assert!(err);
        assert_eq!(got, "set slate.url to send ideas to slate");
    }
}
