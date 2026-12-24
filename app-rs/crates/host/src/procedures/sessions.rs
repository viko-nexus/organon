//! `sessions.list`, `sessions.get`, `sessions.read` and `sessions.resume` (trpc/router/sessions): a
//! workspace's chats, for the CLI.

use serde_json::{Value, json};

use super::agent_configs::{self, Reopened};
use super::{Answer, Caller, Ctx, config::is_uuid, input::object, read_db};
use crate::chat_db::{self, ChatSessionRow};
use crate::chat_reads::{self, LiveSessions, Query};
use crate::trpc::{Call, Output, procedure_error};
use rusqlite::OptionalExtension;

pub(super) async fn answer(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    settled(found(&ctx, &call, caller.chats).await)
}

pub(super) async fn resume(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    settled(resumed(&ctx, &call, caller).await)
}

fn settled(result: Result<Value, Answer>) -> Answer {
    result.map_or_else(
        |refused| refused,
        |value| Answer::Value(Output::json(value)),
    )
}

fn refused(code: &str, message: &str, call: &Call) -> Answer {
    let (shape, meta) = procedure_error(code, message, &call.path);
    Answer::Error(shape, meta)
}

async fn found(ctx: &Ctx, call: &Call, live: Option<LiveSessions>) -> Result<Value, Answer> {
    let input = object(call).ok_or(Answer::Original)?;
    // Only the fields of the procedure's own schema, which the chat reads share.
    let pick = |keys: &[&str]| {
        let fields = keys.iter().filter_map(|key| input.get_key_value(*key));
        Value::Object(fields.map(|(k, v)| (k.clone(), v.clone())).collect())
    };
    let query = match call.path.as_str() {
        "sessions.list" => Query::parse("listSessions", pick(&["workspaceId", "limit"])),
        "sessions.get" => Query::parse("getSession", pick(&["sessionId"])),
        _ => Query::parse("getItems", pick(&["sessionId", "limit", "before"])),
    };
    let query = query.ok_or(Answer::Original)?;
    let list = call.path == "sessions.list";
    if list {
        require_workspace(ctx, call).await?;
    } else {
        require_chat(ctx, call).await?;
    }
    let data = async {
        let answers = chat_reads::answer(ctx.db_path.as_deref(), vec![query], live?).await?;
        let mut data = answers.into_iter().next()??["result"]["data"].take();
        if list {
            data.as_array_mut()?
                .retain(|chat| chat["harness"].as_str().is_some_and(is_chat_agent));
        }
        Some(data)
    };
    data.await.ok_or(Answer::Original)
}

/// Gives a resume its command ID here: when Rust hands the chat back, host-service asks with the
/// same one, and the agent is not started a second time.
pub(crate) fn name_resume(call: &mut Call) {
    if call.path == "sessions.resume"
        && let Some(Value::Object(input)) = call.input.as_mut().and_then(|i| i.get_mut("json"))
        && !input.contains_key("commandId")
        && let Some(id) = crate::js::random_uuid()
    {
        input.insert("commandId".into(), json!(id));
    }
}

/// Opens a stopped chat again, on the agent configuration it ran under when that still runs its
/// CLI. Node answers for an agent this host does not run.
async fn resumed(ctx: &Ctx, call: &Call, caller: Caller) -> Result<Value, Answer> {
    let command = named(call, "commandId").filter(|id| is_uuid(id));
    let command = command.ok_or(Answer::Original)?;
    let chat = require_chat(ctx, call).await?;
    let (Some(live), Some(native), Some(preset)) = (
        caller.chats,
        caller.native,
        crate::native_chat::preset(&chat.harness),
    ) else {
        return Err(Answer::Original);
    };
    // Node still lists a chat whose agent died.
    let runs = live.get(&chat.session_id).filter(|_| chat.status != "dead");
    if let Some(terminal) = runs {
        return Ok(json!({
            "kind":"chat","sessionId":chat.session_id,
            "terminalId":terminal.as_ref().unwrap_or(&chat.session_id),"label":preset,
        }));
    }
    // Node may still find the agent session of a chat it made in its journal.
    let agent_session = chat.harness_session_id.ok_or(Answer::Original)?;
    let Reopened {
        config,
        label,
        notice,
    } = read_db(ctx, move |conn| {
        agent_configs::reopened(conn, chat.agent_config_id.as_deref(), preset)
    })
    .await
    .flatten()
    .ok_or(Answer::Original)?;
    let start = json!({
        "commandId":command,"workspaceId":chat.scope_id,"harness":chat.harness,
        "agentConfigId":config,"terminalId":crate::js::random_uuid(),
        "resume":{"harnessSessionId":agent_session},
    });
    let mut opened = native
        .create_for_host(&start)
        .await
        .map_err(|error| refused("CONFLICT", &format!("{error:#}"), call))?
        .ok_or(Answer::Original)?;
    let mut answer = json!({
        "kind":"chat","sessionId":opened["sessionId"].take(),
        "terminalId":opened["terminalId"].take(),"label":label,
    });
    if answer["terminalId"].is_null() {
        answer["terminalId"] = answer["sessionId"].clone();
    }
    if let Some(notice) = notice {
        answer["notice"] = json!(notice);
    }
    Ok(answer)
}

fn named(call: &Call, key: &str) -> Option<String> {
    Some(object(call)?.get(key)?.as_str()?.to_owned())
}

/// `requireSessionWorkspace`: the workspace the call names.
async fn require_workspace(ctx: &Ctx, call: &Call) -> Result<String, Answer> {
    let id = named(call, "workspaceId").filter(|id| is_uuid(id));
    let id = id.ok_or(Answer::Original)?;
    let workspace = id.clone();
    let known = read_db(ctx, move |conn| {
        conn.query_row(
            "select 1 from workspaces where id = ?1 and archived_at is null",
            [&workspace],
            |_| Ok(()),
        )
        .optional()
    })
    .await
    .ok_or(Answer::Original)?;
    known.ok_or_else(|| {
        let message = format!("Workspace {id} not found on this host — it may have been deleted.");
        Answer::not_found(&message, &call.path)
    })?;
    Ok(id)
}

/// `requireChatSession`: the chat the call names, in its workspace.
pub(super) async fn require_chat(ctx: &Ctx, call: &Call) -> Result<ChatSessionRow, Answer> {
    let id = named(call, "sessionId").filter(|id| !id.is_empty());
    let id = id.ok_or(Answer::Original)?;
    let workspace = require_workspace(ctx, call).await?;
    let wanted = id.clone();
    let chat = chat_db::read_chat_db(ctx.db_path.as_deref(), move |conn| {
        chat_db::read_session_row(conn, &wanted)
    })
    .await
    .ok_or(Answer::Original)?
    .filter(|chat| chat.scope_id == workspace)
    .ok_or_else(|| {
        let message = format!("Chat session {id} not found in workspace {workspace}.");
        Answer::not_found(&message, &call.path)
    })?;
    if !is_chat_agent(&chat.harness) {
        return Err(refused(
            "BAD_REQUEST",
            "This is not an ACP chat session.",
            call,
        ));
    }
    Ok(chat)
}

/// `presetForAcpHarness` knows it.
fn is_chat_agent(harness: &str) -> bool {
    crate::native_chat::preset(harness).is_some()
}
