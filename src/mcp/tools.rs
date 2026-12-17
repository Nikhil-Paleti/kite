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
                    "openWorldHint": false,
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

async fn run(state: &AppState, _caller: &Caller, name: &str, args: Value) -> ToolResult {
    match name {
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
    let per_side = 5;
    Ok(state
        .db
        .call(move |c| {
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
}
