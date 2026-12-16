//! `sessions.list`, `sessions.get` and `sessions.read` (trpc/router/sessions): a workspace's chats,
//! for the CLI. What has no plain answer, such as an unknown chat, is host-service's to refuse.

use serde_json::{Value, json};

use super::{Answer, Caller, Ctx, config::is_uuid, input::object, read_db};
use crate::chat_reads::{self, LiveSessions, Query};
use crate::trpc::{Call, Output};
use rusqlite::OptionalExtension;

pub(super) async fn answer(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    match found(&ctx, &call, caller.chats).await {
        Some(value) => Answer::Value(Output::json(value)),
        None => Answer::Original,
    }
}

async fn found(ctx: &Ctx, call: &Call, live: Option<LiveSessions>) -> Option<Value> {
    let input = object(call)?;
    let workspace = input
        .get("workspaceId")?
        .as_str()
        .filter(|id| is_uuid(id))?
        .to_owned();
    // Only the fields of the procedure's own schema, which the chat reads share.
    let pick = |keys: &[&str]| {
        let fields = keys.iter().filter_map(|key| input.get_key_value(*key));
        Value::Object(fields.map(|(k, v)| (k.clone(), v.clone())).collect())
    };
    let queries = match call.path.as_str() {
        "sessions.list" => vec![("listSessions", pick(&["workspaceId", "limit"]))],
        "sessions.get" => vec![("getSession", pick(&["sessionId"]))],
        _ => vec![
            ("getSession", pick(&["sessionId"])),
            ("getItems", pick(&["sessionId", "limit", "before"])),
        ],
    };
    let queries = queries
        .into_iter()
        .map(|(path, input)| Query::parse(path, input))
        .collect::<Option<Vec<_>>>()?;
    let id = workspace.clone();
    read_db(ctx, move |conn| {
        conn.query_row(
            "select 1 from workspaces where id = ?1 and archived_at is null",
            [&id],
            |_| Ok(()),
        )
        .optional()
    })
    .await??;
    let mut answers = chat_reads::answer(ctx.db_path.as_deref(), queries, live?)
        .await?
        .into_iter()
        .map(|answer| Some(answer?["result"]["data"].take()))
        .collect::<Option<Vec<_>>>()?;
    if call.path == "sessions.list" {
        let mut chats = answers.pop()?;
        chats
            .as_array_mut()?
            .retain(|chat| is_chat_agent(&chat["harness"]));
        return Some(chats);
    }
    let session = &answers.first()?["session"];
    (session["scopeId"] == json!(workspace) && is_chat_agent(&session["harness"])).then_some(())?;
    answers.pop()
}

/// `presetForAcpHarness` knows it.
fn is_chat_agent(harness: &Value) -> bool {
    matches!(
        harness.as_str(),
        Some("claude-acp" | "codex-acp" | "opencode-acp" | "pi-acp" | "agy-acp")
    )
}
