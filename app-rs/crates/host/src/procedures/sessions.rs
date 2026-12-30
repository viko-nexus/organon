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

/// `sessions.closedMidTurn`, `resumeClosedMidTurn` and `keepClosedMidTurnPaused` with no
/// original (`ORGANON_NEXT_HOST_ONLY=1`, 7-8c-3): only this host's chats a restart cut off, which
/// the original lists after its own.
pub(super) async fn cut_off(_ctx: Ctx, call: Call, caller: Caller) -> Answer {
    // With no original and no chats run here, none was cut off.
    let Some(native) = caller.native else {
        let none = match call.path.as_str() {
            "sessions.closedMidTurn" => json!([]),
            "sessions.resumeClosedMidTurn" => json!({"resumed":0}),
            _ => json!({"ok":true}),
        };
        return Answer::Value(Output::json(none));
    };
    let result = match call.path.as_str() {
        "sessions.closedMidTurn" => native.cut_off().await.map(crate::native_chat::offered),
        "sessions.resumeClosedMidTurn" => native
            .resume_cut_off()
            .await
            .map(|resumed| json!({"resumed":resumed})),
        _ => native
            .keep_cut_off_paused()
            .await
            .map(|()| json!({"ok":true})),
    };
    match result {
        Ok(value) => Answer::Value(Output::json(value)),
        Err(error) => {
            eprintln!("[sessions] {}: {error:#}", call.path);
            refused("INTERNAL_SERVER_ERROR", "Internal server error", &call)
        }
    }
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
        "sessions.list" => Query::parse(
            "listSessions",
            pick(&["workspaceId", "limit"]),
            ctx.next_node_chatless,
        ),
        "sessions.get" => Query::parse("getSession", pick(&["sessionId"]), ctx.next_node_chatless),
        _ => Query::parse(
            "getItems",
            pick(&["sessionId", "limit", "before"]),
            ctx.next_node_chatless,
        ),
    };
    let query = query.ok_or(Answer::Original)?;
    let list = call.path == "sessions.list";
    if list {
        require_workspace(ctx, call).await?;
    } else {
        require_chat(ctx, call).await?;
    }
    let data = async {
        let answers = chat_reads::answer(
            ctx.db_path.as_deref(),
            vec![query],
            live?,
            ctx.next_node_chatless,
        )
        .await?;
        let mut data = answers.into_iter().next()??["result"]["data"].take();
        if list {
            data.as_array_mut()?
                .retain(|chat| chat["harness"].as_str().is_some_and(is_chat_agent));
        }
        Some(data)
    };
    data.await.ok_or(Answer::Original)
}

/// Gives a resume or a create its command ID here: when Rust hands the call back, host-service
/// asks with the same one, and the agent is not started a second time.
pub(crate) fn name_resume(call: &mut Call) {
    if matches!(call.path.as_str(), "sessions.resume" | "sessions.create")
        && let Some(Value::Object(input)) = call.input.as_mut().and_then(|i| i.get_mut("json"))
        && !input.contains_key("commandId")
        && let Some(id) = crate::js::random_uuid()
    {
        input.insert("commandId".into(), json!(id));
    }
}

/// Opens a stopped chat again, on the agent configuration it ran under when that still runs its
/// CLI. Node answers for an agent this host does not run, unless Node runs no chats (7-r4).
async fn resumed(ctx: &Ctx, call: &Call, caller: Caller) -> Result<Value, Answer> {
    let here = |answer: Answer| match answer {
        Answer::Original if ctx.next_node_chatless => refused(
            "PRECONDITION_FAILED",
            "This chat cannot be opened again here.",
            call,
        ),
        answer => answer,
    };
    resume_here(ctx, call, caller).await.map_err(here)
}

async fn resume_here(ctx: &Ctx, call: &Call, caller: Caller) -> Result<Value, Answer> {
    let command = named(call, "commandId").filter(|id| is_uuid(id));
    let command = command.ok_or(Answer::Original)?;
    let mut chat = require_chat(ctx, call).await?;
    let (Some(live), Some(native), Some(preset)) = (
        caller.chats,
        caller.native,
        crate::native_chat::preset(&chat.harness),
    ) else {
        return Err(Answer::Original);
    };
    // Node copies the agent session ID from its journal into the row, as `getSession` does here.
    if ctx.next_node_chatless && chat.harness_session_id.is_none() {
        let (id, epoch) = (chat.session_id.clone(), chat.epoch.clone());
        chat.harness_session_id = chat_db::read_chat_db(ctx.db_path.as_deref(), move |conn| {
            chat_db::reduce_journal(conn, &id, &epoch)
        })
        .await
        .flatten()
        .and_then(|snapshot| snapshot.harness_session_id);
    }
    // Node still lists a chat whose agent died.
    let runs = live.get(&chat.session_id).filter(|_| chat.status != "dead");
    if let Some(terminal) = runs {
        return Ok(json!({
            "kind":"chat","sessionId":chat.session_id,
            "terminalId":terminal.as_ref().unwrap_or(&chat.session_id),"label":preset,
        }));
    }
    // Node may still find the agent session of a chat it made in its journal, never of a chat
    // this host made.
    let own = ctx.next_chat_direct && crate::chat_journal::rust_owned(&chat.session_id);
    let agent_session = chat.harness_session_id.ok_or_else(|| {
        if own {
            refused(
                "PRECONDITION_FAILED",
                "This chat has no saved provider session to resume.",
                call,
            )
        } else {
            Answer::Original
        }
    })?;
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
        .create_for_host(&start, None)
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

/// `sessions.create` for an agent this host runs (`ORGANON_NEXT_CHAT_DIRECT=1`): what
/// `createChatSessionInWorkspace` does before it asks this host for the chat, and its prompt.
/// The original keeps attachments, a continued or resumed chat, a start mode, a session workspace
/// (it trusts the folder), an empty agent table (it seeds it), an agent this host does not run,
/// and every refusal, so their answers stay its own.
pub(super) async fn create(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    settled(
        created(&ctx, &call, caller, false)
            .await
            .map(|(chat, _)| chat)
            .map_err(|failed| failed.answer),
    )
}

/// A create that failed, and whether its chat runs: only its prompt failed after the start.
pub(in crate::procedures) struct Failed {
    pub answer: Answer,
    pub started: bool,
}

impl From<Answer> for Failed {
    fn from(answer: Answer) -> Self {
        Self {
            answer,
            started: false,
        }
    }
}

/// `launchChatAgent` for a create's first chat launch (7-13b): the create above, with the
/// launch's fields and a new command ID, answered as `runAgentInWorkspace` answers a chat. A
/// launch with a field the create does not take (attachments, a mode) is the original's. Behind
/// the live launch flag it also takes the live model, effort and Fast mode the create's
/// `check_launches` let through. `Err` when it failed here.
pub(in crate::procedures) async fn launch_chat(
    ctx: Ctx,
    native: std::sync::Arc<crate::native_chat::NativeChat>,
    workspace: String,
    launch: serde_json::Map<String, Value>,
) -> Result<Answer, Failed> {
    let Some(command) = crate::js::random_uuid() else {
        return Ok(Answer::Original);
    };
    let mut input: serde_json::Map<String, Value> = launch
        .into_iter()
        .filter(|(key, _)| key != "surface")
        .collect();
    input.insert("workspaceId".into(), json!(workspace));
    input.insert("commandId".into(), json!(command));
    let call = Call {
        path: "sessions.create".into(),
        input: Some(json!({ "json": input })),
    };
    let caller = Caller {
        user_id: None,
        client_machine_id: None,
        chats: None,
        native: Some(native),
        gone: super::Gone::default(),
        relayed: false,
    };
    match created(&ctx, &call, caller, true).await {
        Ok((chat, harness)) => Ok(Answer::Value(Output::json(launched_chat(&chat, harness)))),
        Err(Failed {
            answer: Answer::Original,
            ..
        }) => Ok(Answer::Original),
        Err(failed) => Err(failed),
    }
}

/// `launchChatAgent`'s answer for a created chat: the terminal it shows in, and the chat.
pub(in crate::procedures) fn launched_chat(chat: &Value, harness: &str) -> Value {
    let mut ran = json!({
        "kind": "terminal",
        "sessionId": chat["terminalId"],
        "label": chat["label"],
        "chatSessionId": chat["sessionId"],
    });
    if let Some(agent) = crate::native_chat::preset(harness) {
        ran["chatAgentId"] = json!(agent);
    }
    ran
}

/// The created chat, and the harness it runs. `launched` for a create's first chat launch, whose
/// picks the create checked, live ones too behind the live launch flag.
async fn created(
    ctx: &Ctx,
    call: &Call,
    caller: Caller,
    launched: bool,
) -> Result<(Value, &'static str), Failed> {
    let live = launched && ctx.next_live_launch_options;
    let input = object(call).ok_or(Answer::Original)?;
    let known = input.keys().all(|key| {
        matches!(
            key.as_str(),
            "workspaceId" | "agent" | "prompt" | "model" | "effort" | "commandId"
        ) || launched && key == "fast"
    });
    let text = |key: &str| match input.get(key) {
        None => Some(None),
        Some(Value::String(text)) if !text.is_empty() => Some(Some(text.clone())),
        Some(_) => None,
    };
    let prompt = match input.get("prompt") {
        None => String::new(),
        Some(Value::String(prompt)) => prompt.clone(),
        Some(_) => return Err(Answer::Original.into()),
    };
    let (true, Some(Some(agent)), Some(model), Some(effort), Some(fast), Some(Some(command))) = (
        known,
        text("agent"),
        text("model"),
        text("effort"),
        // Without the flag the create's check let `fast` through unread, as zod drops it.
        if live { text("fast") } else { Some(None) },
        text("commandId"),
    ) else {
        return Err(Answer::Original.into());
    };
    if !is_uuid(&command) {
        return Err(Answer::Original.into());
    }
    // As `native_trpc` refuses it: receipts take lower case, so Node would create with none.
    if command.bytes().any(|b| b.is_ascii_uppercase()) {
        let message = "A create command ID must be a lower-case UUID";
        return Err(refused("CONFLICT", message, call).into());
    }
    let workspace = require_workspace(ctx, call).await?;
    let (native, Some(terminal)) = (
        caller.native.ok_or(Answer::Original)?,
        crate::js::random_uuid(),
    ) else {
        return Err(Answer::Original.into());
    };
    let place = workspace.clone();
    let config = read_db(ctx, move |conn| {
        let in_project = conn.query_row(
            "select project_id is not null from workspaces where id = ?1",
            [&place],
            |row| row.get::<_, bool>(0),
        )?;
        if !in_project || !agent_configs::has_agents(conn)? {
            return Ok(None);
        }
        crate::terminal_agents::persistence::resolve_agent_config(conn, &agent)
    })
    .await
    .flatten()
    .ok_or(Answer::Original)?;
    let preset = chat_preset(&config.preset_id, &config.command);
    let harness = chat_harness(&preset).ok_or(Answer::Original)?;
    // A live model the catalog lacks was checked against the agent's own list already.
    if !live {
        crate::terminal_agents::launch::validate_config_model(&config, &preset, model.as_deref())
            .map_err(|_| Answer::Original)?;
    }
    let mut start = json!({
        "commandId":command,"workspaceId":workspace,"harness":harness,
        "agentConfigId":config.id,"terminalId":terminal,
    });
    if let Some(model) = model {
        start["modelId"] = json!(model);
    }
    if let Some(effort) = effort {
        start["effortId"] = json!(effort);
    }
    // As host-service words the front door's refusals (`/next/chats/create`, then `prompt`).
    let internal = |message: String| refused("INTERNAL_SERVER_ERROR", &message, call);
    let chat = native.clone().create_for_host(&start, fast).await;
    let chat = chat.map_err(|error| Failed {
        // A create that panicked may have committed its chat first.
        started: error.downcast_ref::<tokio::task::JoinError>().is_some(),
        answer: internal(format!("{error:#}")),
    })?;
    let chat = chat.ok_or(Answer::Original)?;
    let id = chat["sessionId"]
        .as_str()
        .ok_or(Answer::Original)?
        .to_owned();
    if !crate::js::trim(&prompt).is_empty() {
        let message = json!({
            "commandId":command,"sessionId":id,
            "clientId":format!("organon-sessions:{command}"),
            "content":[{"type":"text","text":prompt}],
        });
        let sent = native.command(&id, "prompt", &message).await;
        sent.map_err(|error| Failed {
            answer: internal(error.to_string()),
            started: true,
        })?;
    }
    let terminal = chat["terminalId"].as_str().unwrap_or(&id);
    let chat = json!({"kind":"chat","sessionId":id,"terminalId":terminal,"label":config.label});
    Ok((chat, harness))
}

/// `chatLaunchPresetId`: a custom agent that runs `claude` or `codex` chats as that CLI.
/// The ACP harness a chat with `preset` runs on.
pub(super) fn chat_harness(preset: &str) -> Option<&'static str> {
    match preset {
        "claude" => Some("claude-acp"),
        "codex" => Some("codex-acp"),
        "opencode" => Some("opencode-acp"),
        "agy" => Some("agy-acp"),
        _ => None,
    }
}

pub(super) fn chat_preset(preset: &str, command: &str) -> String {
    let launch = crate::terminal_agents::launch::launch_preset_id(preset, command);
    let program = crate::js::trim(command)
        .split(crate::js::is_space)
        .next()
        .and_then(|token| token.rsplit(['/', '\\']).next())
        .unwrap_or_default()
        .to_lowercase();
    let program = program.strip_suffix(".exe").unwrap_or(&program);
    match program {
        "claude" | "codex" if preset.starts_with("custom") => program.to_owned(),
        _ => launch,
    }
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
