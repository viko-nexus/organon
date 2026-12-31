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

/// `sessions.closedMidTurn`, `resumeClosedMidTurn` and `keepClosedMidTurnPaused`: this host's
/// chats a restart cut off. A list that cannot be read is empty, as the original's is.
pub(super) async fn cut_off(_ctx: Ctx, call: Call, caller: Caller) -> Answer {
    // With no chats run here, none was cut off.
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
        Err(error) if call.path == "sessions.closedMidTurn" => {
            eprintln!("[sessions] the Rust host's cut-off chats: {error:#}");
            Answer::Value(Output::json(json!([])))
        }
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
        let mut data = answers.into_iter().next()?["result"]["data"].take();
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
/// CLI. One this host cannot open is refused: Node runs no chats (D-128).
async fn resumed(ctx: &Ctx, call: &Call, caller: Caller) -> Result<Value, Answer> {
    let here = |answer: Answer| match answer {
        Answer::Original => refused(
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
    let from_journal = chat.harness_session_id.is_none();
    if from_journal {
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
    let own = crate::chat_journal::rust_owned(&chat.session_id);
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
    // A chat Node made is taken over, and so closed, only when its row names its agent session.
    if !own && from_journal {
        native
            .note_agent_session(&chat.session_id, &agent_session)
            .await
            .map_err(|error| refused("CONFLICT", &format!("{error:#}"), call))?;
    }
    let replaces = chat.session_id.clone();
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
    let mut resume = json!({ "harnessSessionId": agent_session });
    if !own {
        resume["replacesSessionId"] = json!(replaces);
    }
    let start = json!({
        "commandId":command,"workspaceId":chat.scope_id,"harness":chat.harness,
        "agentConfigId":config,"terminalId":crate::js::random_uuid(),
        "resume":resume,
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

/// `sessions.create` (`createChatSessionInWorkspace`): the prompt goes on in the chat
/// `continueSessionId` still runs, or a new chat starts here with its first prompt and
/// attachments. A session workspace's folder is trusted first, and an empty agent table seeded.
pub(super) async fn create(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    settled(created(&ctx, &call, caller).await)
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

/// `createChatSessionSchema`, strict.
struct CreateInput {
    agent: String,
    prompt: String,
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    resume: Option<String>,
    continued: Option<String>,
    attachments: Vec<String>,
    command: String,
}

/// The input, or `None` when zod refuses it.
fn create_input(input: &serde_json::Map<String, Value>) -> Option<CreateInput> {
    let known = input.keys().all(|key| {
        matches!(
            key.as_str(),
            "workspaceId"
                | "agent"
                | "prompt"
                | "model"
                | "effort"
                | "mode"
                | "resumeSessionId"
                | "continueSessionId"
                | "attachmentIds"
                | "commandId"
        )
    });
    let text = |key: &str| match input.get(key) {
        None => Some(None),
        Some(Value::String(text)) if !text.is_empty() => Some(Some(text.clone())),
        Some(_) => None,
    };
    let prompt = match input.get("prompt") {
        None => String::new(),
        Some(Value::String(prompt)) => prompt.clone(),
        Some(_) => return None,
    };
    let attachments = match input.get("attachmentIds") {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids
            .iter()
            .map(|id| id.as_str().filter(|id| is_uuid(id)).map(str::to_owned))
            .collect::<Option<_>>()?,
        Some(_) => return None,
    };
    let (resume, continued) = (text("resumeSessionId")?, text("continueSessionId")?);
    let command = text("commandId")?.filter(|id| is_uuid(id))?;
    (known && !(resume.is_some() && continued.is_some())).then_some(())?;
    Some(CreateInput {
        agent: text("agent")??,
        prompt,
        model: text("model")?,
        effort: text("effort")?,
        mode: text("mode")?,
        resume,
        continued,
        attachments,
        command,
    })
}

async fn created(ctx: &Ctx, call: &Call, caller: Caller) -> Result<Value, Answer> {
    let input = object(call).as_ref().and_then(create_input);
    let input = input.ok_or(Answer::Original)?;
    // As `native_trpc` refuses it: receipts take lower case, so Node would create with none.
    if input.command.bytes().any(|b| b.is_ascii_uppercase()) {
        let message = "A create command ID must be a lower-case UUID";
        return Err(refused("CONFLICT", message, call));
    }
    let workspace = require_workspace(ctx, call).await?;
    let internal = || refused("INTERNAL_SERVER_ERROR", "Internal server error", call);
    agent_configs::seed_defaults_locked(ctx)
        .await
        .ok_or_else(internal)?;
    let target = chat_target(
        ctx,
        &input.agent,
        (input.model.as_deref(), input.mode.as_deref()),
        &input.attachments,
        true,
        call,
    )
    .await?;
    let target = target.ok_or_else(|| {
        let message = format!(
            "Agent {} or its attachments cannot be used with ACP chat. No terminal was launched.",
            input.agent
        );
        refused("BAD_REQUEST", &message, call)
    })?;
    let native = caller.native;
    if let (Some(continued), Some(native)) = (&input.continued, &native)
        && input.model.is_none()
        && input.effort.is_none()
        && input.mode.is_none()
        && input.attachments.is_empty()
        && let Some(layer) = super::terminals::layer(ctx)
    {
        let terminal = crate::chat_journal::rust_owned(continued)
            .then(|| layer.store.terminal_of_chat(continued))
            .flatten();
        let run = super::agents::Run {
            workspace: workspace.clone(),
            agent: input.agent.clone(),
            prompt: input.prompt.clone(),
            continue_terminal: terminal.clone(),
            ..Default::default()
        };
        if let Some(terminal) = terminal
            && let Some((chat, _)) = super::agents::chat_continuation(ctx, &layer, &run).await
            && &chat == continued
        {
            let message = json!({
                "workspaceId":workspace,"sessionId":continued,"prompt":input.prompt,
                "commandId":input.command,
            });
            let sent = crate::front_door::native_sessions_command(native, "prompt", &message);
            let sent = sent
                .await
                .map_err(|error| refused("INTERNAL_SERVER_ERROR", &format!("{error:#}"), call))?;
            return Ok(json!({
                "kind":"chat","sessionId":sent["sessionId"],"terminalId":terminal,
                "label":target.config.label,
            }));
        }
    }
    trust_session_folder(ctx, &workspace, &target.config).await;
    let start = StartChat {
        workspace: &workspace,
        command: &input.command,
        prompt: &input.prompt,
        model: input.model.as_deref(),
        effort: input.effort.as_deref(),
        mode: input.mode.as_deref(),
        resume: input.resume.as_deref(),
        fast: None,
    };
    start_chat(native, &target, start, call)
        .await
        .map_err(|failed| failed.answer)
}

/// What a chat [`start_chat`] makes starts with.
pub(in crate::procedures) struct StartChat<'a> {
    pub workspace: &'a str,
    pub command: &'a str,
    pub prompt: &'a str,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub resume: Option<&'a str>,
    /// A create's checked Fast mode pick.
    pub fast: Option<String>,
}

/// `chatLaunchTarget`'s answer: the agent's configuration, the harness its chats run on, and the
/// attachments its first prompt carries.
pub(in crate::procedures) struct Target {
    pub config: crate::terminal_agents::persistence::AgentConfig,
    pub harness: &'static str,
    pub parts: Vec<Value>,
}

/// `chatLaunchTarget`: `Ok(None)` when the agent or one of its attachments cannot chat. The model
/// is checked unless `check_model` is off: a create's first launch checked its live picks already.
pub(in crate::procedures) async fn chat_target(
    ctx: &Ctx,
    agent: &str,
    (model, mode): (Option<&str>, Option<&str>),
    attachments: &[String],
    check_model: bool,
    call: &Call,
) -> Result<Option<Target>, Answer> {
    let internal = |message: String| refused("INTERNAL_SERVER_ERROR", &message, call);
    let mut parts = Vec::with_capacity(attachments.len());
    if !attachments.is_empty() {
        let root = super::attachments::root(ctx)
            .ok_or_else(|| internal("No attachment folder on this host".into()))?;
        let ids = attachments.to_vec();
        let found = tokio::task::spawn_blocking(move || {
            ids.iter()
                .map(|id| super::attachments::chat_part(&root, id))
                .collect::<Result<Option<Vec<_>>, _>>()
        })
        .await
        .map_err(|error| internal(error.to_string()))?
        .map_err(internal)?;
        match found {
            Some(found) => parts = found,
            None => return Ok(None),
        }
    }
    let wanted = agent.to_owned();
    let config = read_db(ctx, move |conn| {
        crate::terminal_agents::persistence::resolve_agent_config(conn, &wanted)
    })
    .await
    .ok_or_else(|| internal("the host database is not readable".into()))?;
    let Some(config) = config else {
        return Ok(None);
    };
    let preset = chat_preset(&config.preset_id, &config.command);
    let Some(harness) = chat_harness(&preset) else {
        return Ok(None);
    };
    let bad = |message: String| refused("BAD_REQUEST", &message, call);
    if check_model {
        crate::terminal_agents::launch::validate_config_model(&config, &preset, model)
            .map_err(bad)?;
    }
    crate::terminal_agents::launch::validate_mode(&preset, &config.label, mode, true)
        .map_err(bad)?;
    Ok(Some(Target {
        config,
        harness,
        parts,
    }))
}

/// `seedAgentFolderTrust` before an agent starts in a session workspace (no project): a standalone
/// repository this host scaffolded inherits no folder trust.
pub(in crate::procedures) async fn trust_session_folder(
    ctx: &Ctx,
    workspace: &str,
    config: &crate::terminal_agents::persistence::AgentConfig,
) {
    let id = workspace.to_owned();
    let folder = read_db(ctx, move |conn| {
        conn.query_row(
            "select worktree_path from workspaces where id = ?1 and project_id is null",
            [&id],
            |row| row.get::<_, String>(0),
        )
        .optional()
    })
    .await
    .flatten();
    if let Some(folder) = folder {
        super::folder_trust::seed(ctx, &folder, config).await;
    }
}

/// `createChatSession`: the chat starts here, then its first prompt with the attachments.
/// Answered as `{ kind: "chat", sessionId, terminalId, label }`.
pub(in crate::procedures) async fn start_chat(
    native: Option<std::sync::Arc<crate::native_chat::NativeChat>>,
    target: &Target,
    chat: StartChat<'_>,
    call: &Call,
) -> Result<Value, Failed> {
    let internal = |message: String| refused("INTERNAL_SERVER_ERROR", &message, call);
    let no_chat = || refused("PRECONDITION_FAILED", crate::front_door::NO_CHAT_HERE, call);
    let (Some(native), Some(terminal)) = (native, crate::js::random_uuid()) else {
        return Err(no_chat().into());
    };
    let mut start = json!({
        "commandId":chat.command,"workspaceId":chat.workspace,"harness":target.harness,
        "agentConfigId":target.config.id,"terminalId":terminal,
    });
    for (key, value) in [
        ("modelId", chat.model),
        ("effortId", chat.effort),
        ("modeId", chat.mode),
    ] {
        if let Some(value) = value {
            start[key] = json!(value);
        }
    }
    if let Some(resume) = chat.resume {
        start["resume"] = json!({ "harnessSessionId": resume });
    }
    let created = native.clone().create_for_host(&start, chat.fast).await;
    let created = created.map_err(|error| Failed {
        // A create that panicked may have committed its chat first.
        started: error.downcast_ref::<tokio::task::JoinError>().is_some(),
        answer: internal(format!("{error:#}")),
    })?;
    let created = created.ok_or_else(no_chat)?;
    let id = created["sessionId"]
        .as_str()
        .ok_or_else(|| internal("The chat started without an ID".into()))?
        .to_owned();
    let mut content = Vec::with_capacity(target.parts.len() + 1);
    if !crate::js::trim(chat.prompt).is_empty() {
        content.push(json!({"type":"text","text":chat.prompt}));
    }
    content.extend(target.parts.iter().cloned());
    if !content.is_empty() {
        let message = json!({
            "commandId":chat.command,"sessionId":id,
            "clientId":format!("organon-sessions:{}", chat.command),
            "content":content,
        });
        let sent = native.command(&id, "prompt", &message).await;
        sent.map_err(|error| Failed {
            answer: internal(error.to_string()),
            started: true,
        })?;
    }
    let terminal = created["terminalId"].as_str().unwrap_or(&id);
    Ok(json!({"kind":"chat","sessionId":id,"terminalId":terminal,"label":target.config.label}))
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

/// `chatLaunchPresetId`: a custom agent that runs `claude` or `codex` chats as that CLI.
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
