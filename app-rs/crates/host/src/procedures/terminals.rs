//! The terminal layer's procedures when this host runs it (phase 13, 6-4d-4a): `terminal`
//! (with `daemon`), the `terminalAgents` reads and transcripts, `notifications.hook` and
//! `ports`. Input zod would refuse goes to the original, which refuses it the same way.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{Answer, Ctx, input, read_db, write_db};
use crate::terminal::{CreateOptions, ErrorKind, TerminalError};
use crate::terminal_agents::{ListFilter, hook, matches_agent_binding, queries};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::{Call, Output, procedure_error};

/// A call that came while the layer was starting: run once it runs.
pub(super) async fn after_start(ctx: Ctx, call: Call, caller: super::Caller) -> Answer {
    let ready = match &ctx.bridge {
        Some(bridge) => bridge.terminals_ready().await,
        None => None,
    };
    if ready.is_none() {
        return error(
            "SERVICE_UNAVAILABLE",
            "The terminal layer is not running",
            &call.path,
        );
    }
    match super::lookup(&call.path, &ctx) {
        Some(procedure) => (procedure.run)(ctx, call, caller).await,
        None => Answer::Refused,
    }
}

pub(crate) fn layer(ctx: &Ctx) -> Option<Arc<TerminalLayer>> {
    ctx.bridge.as_ref()?.terminals()
}

pub(super) fn value(json: impl Serialize) -> Answer {
    match serde_json::to_value(json) {
        Ok(json) => Answer::Value(Output::json(json)),
        Err(_) => Answer::Refused,
    }
}

pub(super) fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

pub(super) fn internal(error: impl std::fmt::Display, path: &str) -> Answer {
    self::error("INTERNAL_SERVER_ERROR", &error.to_string(), path)
}

/// `toTerminalSessionError`.
pub(super) fn terminal_error(failure: &TerminalError, path: &str) -> Answer {
    let code = match failure.kind {
        ErrorKind::SessionWrongWorkspace | ErrorKind::WorktreeInaccessible => "FORBIDDEN",
        ErrorKind::SessionNotFound
        | ErrorKind::SessionExited
        | ErrorKind::SessionNotActive
        | ErrorKind::WorkspaceNotFound
        | ErrorKind::WorktreeGone => "NOT_FOUND",
        ErrorKind::DaemonUnavailable => "SERVICE_UNAVAILABLE",
        ErrorKind::TerminalStartFailed => "INTERNAL_SERVER_ERROR",
    };
    error(code, &failure.error, path)
}

/// A key zod reads as `z.string().optional()`: `Err` for anything else.
fn optional_string(input: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

pub(super) fn string(input: &Map<String, Value>, key: &str) -> Option<String> {
    optional_string(input, key).ok().flatten()
}

/// `z.number().int().positive()`.
fn positive_int(value: &Value) -> Option<u64> {
    let n = value.as_f64()?;
    (n > 0.0 && n.fract() == 0.0 && n <= 9_007_199_254_740_991.0).then_some(n as u64)
}

fn optional_positive(input: &Map<String, Value>, key: &str) -> Result<Option<u64>, ()> {
    input
        .get(key)
        .map(|v| positive_int(v).ok_or(()))
        .transpose()
}

/// `terminalColorsSchema`, with the keys it does not know left out as zod strips them.
pub(super) fn colors(value: &Value) -> Option<Value> {
    static RGB: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").expect("valid"));
    let rgb = |v: &Value| v.as_str().is_some_and(|s| RGB.is_match(s));
    let map = value.as_object()?;
    let mut out = Map::new();
    for key in ["foreground", "background", "cursor"] {
        let color = map.get(key).filter(|v| rgb(v))?;
        out.insert(key.into(), color.clone());
    }
    match map.get("ansi") {
        None => {}
        Some(Value::Array(ansi)) if ansi.len() == 16 && ansi.iter().all(rgb) => {
            out.insert("ansi".into(), Value::Array(ansi.clone()));
        }
        Some(_) => return None,
    }
    Some(Value::Object(out))
}

/// `createSession` and `launchSession` (which needs a command).
pub(super) async fn create_session(ctx: Ctx, call: Call, launch: bool) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let read = || -> Result<_, ()> {
        let workspace = string(&input, "workspaceId").ok_or(())?;
        let terminal = optional_string(&input, "terminalId")?;
        let command = optional_string(&input, "initialCommand")?
            .map(|c| crate::js::trim(&c).to_owned())
            .filter(|c| !c.is_empty());
        if launch && command.is_none() {
            return Err(());
        }
        let colors = input
            .get("colors")
            .map(|c| colors(c).ok_or(()))
            .transpose()?;
        Ok((
            workspace,
            terminal,
            command,
            optional_string(&input, "cwd")?,
            optional_string(&input, "themeType")?,
            colors,
            optional_positive(&input, "cols")?,
            optional_positive(&input, "rows")?,
        ))
    };
    let Ok((workspace, terminal, command, cwd, theme, colors, cols, rows)) = read() else {
        return Answer::Refused;
    };
    let Some(terminal) = terminal.or_else(crate::js::random_uuid) else {
        return internal("no random id", &call.path);
    };
    let mut opts = CreateOptions::new(&terminal, &workspace);
    opts.theme_type = crate::terminal::routes::theme(theme.as_deref());
    opts.colors = colors;
    opts.initial_command = command;
    opts.cwd = cwd;
    opts.cols = cols.map(Value::from);
    opts.rows = rows.map(Value::from);
    match layer.terminals.create(opts).await {
        Ok(session) => value(json!({ "terminalId": session.terminal_id, "status": "active" })),
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

/// `createCommandSession` (phase 33): a one-off command, or a login shell, with no workspace.
/// It runs anything on this machine, so a relayed caller is refused.
pub(super) async fn create_command_session(ctx: Ctx, call: Call, caller: super::Caller) -> Answer {
    if caller.relayed {
        return error(
            "FORBIDDEN",
            crate::terminal::routes::COMMAND_RELAYED,
            &call.path,
        );
    }
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let read = || -> Result<_, ()> {
        let command = optional_string(&input, "command")?
            .map(|c| crate::js::trim(&c).to_owned())
            .filter(|c| !c.is_empty());
        let colors = input
            .get("colors")
            .map(|c| colors(c).ok_or(()))
            .transpose()?;
        Ok((
            command,
            optional_string(&input, "cwd")?,
            optional_string(&input, "themeType")?,
            colors,
            optional_positive(&input, "cols")?,
            optional_positive(&input, "rows")?,
        ))
    };
    let Ok((command, cwd, theme, colors, cols, rows)) = read() else {
        return Answer::Refused;
    };
    // The host makes the id, so a caller cannot name a workspace terminal.
    let Some(terminal) =
        crate::js::random_uuid().map(|id| format!("{}{id}", crate::terminal::COMMAND_PREFIX))
    else {
        return internal("no random id", &call.path);
    };
    let mut opts = CreateOptions::command(&terminal, command, cwd);
    opts.theme_type = crate::terminal::routes::theme(theme.as_deref());
    opts.colors = colors;
    opts.cols = cols.map(Value::from);
    opts.rows = rows.map(Value::from);
    match layer.terminals.create(opts).await {
        Ok(session) => value(json!({ "terminalId": session.terminal_id, "status": "active" })),
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

/// `killCommandSession`: ends a command session; a workspace terminal is not found here.
pub(super) async fn kill_command_session(ctx: Ctx, call: Call, caller: super::Caller) -> Answer {
    if caller.relayed {
        return error(
            "FORBIDDEN",
            crate::terminal::routes::COMMAND_RELAYED,
            &call.path,
        );
    }
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let Some(terminal) = string(&input, "terminalId") else {
        return Answer::Refused;
    };
    if !layer
        .terminals
        .session(&terminal)
        .is_some_and(|s| s.command)
    {
        return error("NOT_FOUND", "Command session not found", &call.path);
    }
    layer.terminals.dispose_and_wait(&terminal).await;
    value(json!({ "terminalId": terminal, "status": "disposed" }))
}

pub(super) async fn list(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Ok(input)) = (layer(&ctx), input::plain(&call)) else {
        return Answer::Refused;
    };
    let workspace = match input {
        None => None,
        Some(Value::Object(map)) => match optional_string(&map, "workspaceId") {
            Ok(workspace) => workspace,
            Err(()) => return Answer::Refused,
        },
        Some(_) => return Answer::Refused,
    };
    let sessions = layer.terminals.list_live(workspace.as_deref()).await;
    value(json!({ "sessions": sessions }))
}

/// The `{terminalId, workspaceId}` most calls take.
fn target(call: &Call) -> Option<(Map<String, Value>, String, String)> {
    let input = input::object(call)?;
    let terminal = string(&input, "terminalId")?;
    let workspace = string(&input, "workspaceId")?;
    Some((input, terminal, workspace))
}

pub(super) async fn has_running_process(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((_, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    value(json!({ "running": layer.terminals.has_running_process(&terminal, &workspace) }))
}

pub(super) async fn write_input(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let Some(data) = string(&input, "data") else {
        return Answer::Refused;
    };
    match layer.terminals.write_input(&terminal, &workspace, &data) {
        Ok(()) => value(json!({ "success": true })),
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

/// `send`: to the agent that runs in the terminal, else typed into it. A chat's message goes to
/// the original, which runs the chat.
pub(super) async fn send(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let Some(text) = string(&input, "text") else {
        return Answer::Refused;
    };
    let submit = match input.get("submit") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Answer::Refused,
    };
    if !submit && text.is_empty() {
        return Answer::Refused;
    }
    let store = layer.store.clone();
    let binding = match store.get_chat_or_terminal_agent(&terminal) {
        Ok(binding) => binding.filter(|b| b.ended_at.is_none()),
        Err(e) => return internal(e, &call.path),
    };
    let sent = if binding.is_some() {
        if store
            .get_chat(&terminal)
            .is_some_and(|c| c.chat_session_id.is_some())
        {
            return Answer::Refused;
        }
        send_agent_message(&layer, &terminal, &workspace, &text, submit).await
    } else {
        layer
            .terminals
            .write_message(&terminal, &workspace, &text, submit)
            .await
    };
    match sent {
        Ok(()) => value(json!({ "terminalId": terminal, "submitted": submit })),
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

/// `sendAgentMessage`.
pub(super) async fn send_agent_message(
    layer: &TerminalLayer,
    terminal: &str,
    workspace: &str,
    text: &str,
    submit: bool,
) -> Result<(), TerminalError> {
    let not_active = |error: &str| TerminalError {
        kind: ErrorKind::SessionNotActive,
        error: error.into(),
        transient: false,
        input_staged: false,
    };
    let current = || layer.store.get(terminal).ok().flatten();
    let Some(binding) = current().filter(|b| b.terminal_id == terminal) else {
        return Err(not_active("No agent is running in this terminal"));
    };
    if binding.workspace_id != workspace {
        return Err(TerminalError {
            kind: ErrorKind::SessionWrongWorkspace,
            ..not_active("Agent does not belong to this workspace")
        });
    }
    layer
        .terminals
        .write_agent_message(terminal, workspace, text, submit, || {
            matches_agent_binding(current().as_ref(), &binding)
        })
        .await
}

pub(super) async fn snapshot(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let Ok(max_lines) = optional_positive(&input, "maxLines") else {
        return Answer::Refused;
    };
    let max_lines = max_lines.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
    match layer
        .terminals
        .snapshot(&terminal, &workspace, max_lines)
        .await
    {
        Ok(s) => {
            value(json!({ "terminalId": terminal, "cols": s.cols, "rows": s.rows, "text": s.text }))
        }
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

pub(super) async fn transcript(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let max = crate::terminal::mirror::HANDOFF_MAX_CHARS as u64;
    let max_chars = match optional_positive(&input, "maxChars") {
        Ok(Some(n)) if n > max => return Answer::Refused,
        Ok(n) => n.map(|n| n as usize),
        Err(()) => return Answer::Refused,
    };
    match layer
        .terminals
        .transcript(&terminal, &workspace, max_chars)
        .await
    {
        Ok(t) => value(json!({
            "terminalId": terminal,
            "text": t.text,
            "source": t.source,
            "streamBytes": t.stream_bytes,
        })),
        Err(failure) => terminal_error(&failure, &call.path),
    }
}

fn origin_workspace(
    conn: &rusqlite::Connection,
    terminal: &str,
) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row(
        "select origin_workspace_id from terminal_sessions where id = ?1",
        [terminal],
        |r| r.get(0),
    )
    .optional()
}

pub(super) async fn rename(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let Some(title) = string(&input, "title").filter(|t| t.encode_utf16().count() <= 1_000) else {
        return Answer::Refused;
    };
    let title = crate::terminal::title::normalize(&title);
    let id = terminal.clone();
    let Some(owner) = read_db(&ctx, move |c| origin_workspace(c, &id)).await else {
        return internal("the host database is not readable", &call.path);
    };
    match owner {
        None => return error("NOT_FOUND", "Terminal session not found", &call.path),
        Some(owner) if owner.as_deref() != Some(workspace.as_str()) => {
            return error(
                "FORBIDDEN",
                "Terminal session does not belong to this workspace",
                &call.path,
            );
        }
        Some(_) => {}
    }
    if let Err(e) = layer.terminals.rename(&terminal, title.clone()) {
        return internal(e, &call.path);
    }
    value(json!({ "terminalId": terminal, "title": title }))
}

pub(super) async fn kill_session(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((_, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let path = call.path.as_str();
    let id = workspace.clone();
    let exists = read_db(&ctx, move |c| {
        c.query_row("select 1 from workspaces where id = ?1", [id], |_| Ok(()))
            .optional()
    })
    .await;
    match exists {
        None => return internal("the host database is not readable", path),
        Some(None) => return error("NOT_FOUND", "Workspace not found", path),
        Some(Some(())) => {}
    }
    let forbidden = || {
        error(
            "FORBIDDEN",
            "Terminal session does not belong to this workspace",
            path,
        )
    };
    if layer
        .terminals
        .pending_workspace(&terminal)
        .is_some_and(|w| w != workspace)
    {
        return forbidden();
    }
    let (id, owner_id) = (terminal.clone(), workspace.clone());
    let now = crate::terminal::now();
    let owner = write_db(&ctx, move |tx| {
        tx.execute(
            "insert into terminal_sessions (id, origin_workspace_id, status, created_at, dispose_requested_at)
             values (?1, ?2, 'disposed', ?3, ?3) on conflict do nothing",
            params![id, owner_id, now],
        )?;
        origin_workspace(tx, &id)
    })
    .await;
    match owner {
        None => return internal("the host database is not writable", path),
        Some(None) => return error("NOT_FOUND", "Terminal session not found", path),
        Some(Some(owner)) if owner.as_deref() != Some(workspace.as_str()) => return forbidden(),
        Some(Some(_)) => {}
    }
    // Before the kill: the exit that follows must not leave the agent a resume candidate.
    if let Err(e) = layer.store.mark_terminal_disposed(&terminal) {
        return internal(e, path);
    }
    layer.terminals.dispose_and_wait(&terminal).await;
    value(json!({ "terminalId": terminal, "status": "disposed" }))
}

pub(super) async fn dispose_workspace_sessions(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let Some(workspace) = string(&input, "workspaceId") else {
        return Answer::Refused;
    };
    let (terminated, failed) = layer.terminals.dispose_workspace(&workspace).await;
    value(json!({ "terminated": terminated, "failed": failed }))
}

pub(super) async fn dispose_worktree_sessions(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let Some(worktree) = string(&input, "worktreePath") else {
        return Answer::Refused;
    };
    let (terminated, failed) = layer.terminals.dispose_worktree(&worktree).await;
    value(json!({ "terminated": terminated, "failed": failed }))
}

/// `terminal.daemon.*`.
pub(super) async fn daemon(ctx: Ctx, call: Call) -> Answer {
    let Some(layer) = layer(&ctx) else {
        return Answer::Refused;
    };
    let supervisor = &layer.supervisor;
    let action = call.path.rsplit('.').next().unwrap_or_default().to_owned();
    match action.as_str() {
        "getUpdateStatus" => return value(supervisor.update_status()),
        "getHealth" => return value(supervisor.health()),
        _ => {}
    }
    // `waitForDaemonReady`: the bootstrap has the socket path.
    if let Err(e) = supervisor.ensure().await {
        return internal(format!("{e:#}"), &call.path);
    }
    match action.as_str() {
        "listSessions" => value(
            supervisor
                .list_sessions(std::time::Duration::from_millis(1500))
                .await,
        ),
        "restart" => match supervisor.restart().await {
            Ok(()) => value(json!({ "success": true })),
            Err(e) => internal(format!("{e:#}"), &call.path),
        },
        "update" => value(crate::pty_daemon::supervisor::update_json(
            &supervisor.update().await,
        )),
        _ => Answer::Refused,
    }
}

/// The `terminalAgents` reads and the writes that start no agent.
pub(super) async fn agents(ctx: Ctx, call: Call) -> Answer {
    let Some(layer) = layer(&ctx) else {
        return Answer::Refused;
    };
    let action = call.path.rsplit('.').next().unwrap_or_default().to_owned();
    let input = if action == "list" {
        Some(Map::new())
    } else {
        input::object(&call)
    };
    let Some(input) = input.filter(|input| agent_input_ok(&action, input)) else {
        return Answer::Refused;
    };
    let path = call.path.clone();
    // The store reads the database and files: off the async threads.
    let answer =
        tokio::task::spawn_blocking(move || agents_blocking(&layer, &action, &input)).await;
    match answer {
        Ok(Ok(json)) => Answer::Value(Output::json(json)),
        Ok(Err(AgentsError::NotFound(message))) => error("NOT_FOUND", &message, &path),
        Ok(Err(AgentsError::Other(e))) => internal(format!("{e:#}"), &path),
        Err(e) => internal(e, &path),
    }
}

enum AgentsError {
    NotFound(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for AgentsError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

impl From<serde_json::Error> for AgentsError {
    fn from(e: serde_json::Error) -> Self {
        Self::Other(e.into())
    }
}

/// Input `agent_input_ok` has checked.
fn agents_blocking(
    layer: &TerminalLayer,
    action: &str,
    input: &Map<String, Value>,
) -> Result<Value, AgentsError> {
    let store = &layer.store;
    let text = |key: &str| string(input, key).unwrap_or_default();
    let maybe = |key: &str| string(input, key);
    let (workspace, terminal) = (text("workspaceId"), text("terminalId"));
    Ok(match action {
        "list" => serde_json::to_value(store.list()?)?,
        "listByWorkspace" => serde_json::to_value(store.list_by_workspace(
            &workspace,
            &ListFilter {
                agent_id: maybe("agentId"),
                definition_id: maybe("definitionId"),
            },
        )?)?,
        "subagentTranscript" => {
            serde_json::to_value(store.get_subagent_transcript(&terminal, &text("subagentId")))?
        }
        "findActive" => serde_json::to_value(store.find_active(
            &workspace,
            &text("agentId"),
            maybe("definitionId").as_deref(),
        )?)?,
        "resumeCandidate" => {
            serde_json::to_value(queries::resume_candidate(store, &workspace, &terminal)?)?
        }
        "transcript" => serde_json::to_value(queries::transcript(
            store,
            &workspace,
            &terminal,
            layer.app_home.as_deref(),
        )?)?,
        "get" => serde_json::to_value(queries::get(store, &workspace, &terminal)?)?,
        "resumedSuccessor" => {
            serde_json::to_value(queries::resumed_successor(store, &workspace, &terminal)?)?
        }
        "seedResumeCandidate" => match queries::seed_resume_candidate(
            store,
            &workspace,
            &terminal,
            &text("agentId"),
            &text("agentSessionId"),
            maybe("definitionId").as_deref(),
        )? {
            Some(seeded) => json!({ "seeded": seeded }),
            None => {
                return Err(AgentsError::NotFound(format!(
                    "No terminal {terminal} in workspace {workspace}"
                )));
            }
        },
        "clearWorkspaceStatuses" => {
            store.clear_workspace_statuses(&workspace, maybe("terminalId").as_deref())?;
            layer
                .notifier
                .bindings_changed(&workspace, crate::terminal::now());
            json!({ "success": true })
        }
        other => return Err(AgentsError::Other(anyhow::anyhow!("no action {other}"))),
    })
}

/// What zod accepts for each action; anything else is the original's to refuse.
pub(super) fn agent_input_ok(action: &str, input: &Map<String, Value>) -> bool {
    static CUSTOM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^custom:.+$").expect("valid"));
    let is_string = |key: &str| matches!(input.get(key), Some(Value::String(_)));
    let agent = |key: &str, required: bool| match input.get(key) {
        None => !required,
        Some(Value::String(id)) => super::agent_configs::is_builtin_agent(id),
        Some(_) => false,
    };
    let definition = || match input.get("definitionId") {
        None => true,
        Some(Value::String(id)) => {
            super::agent_configs::is_builtin_agent(id) || CUSTOM.is_match(id)
        }
        Some(_) => false,
    };
    match action {
        "list" => true,
        "listByWorkspace" => is_string("workspaceId") && agent("agentId", false) && definition(),
        "subagentTranscript" => is_string("terminalId") && is_string("subagentId"),
        "findActive" => is_string("workspaceId") && agent("agentId", true) && definition(),
        "resumeCandidate" | "transcript" | "get" | "resumedSuccessor" => {
            is_string("workspaceId") && is_string("terminalId")
        }
        "seedResumeCandidate" => {
            is_string("workspaceId")
                && is_string("terminalId")
                && agent("agentId", true)
                && matches!(input.get("agentSessionId"), Some(Value::String(s)) if !s.is_empty())
                && definition()
        }
        "clearWorkspaceStatuses" => {
            is_string("workspaceId") && optional_string(input, "terminalId").is_ok()
        }
        "resume" => is_string("workspaceId") && is_string("terminalId"),
        "accountRestartCandidates" | "restartAccountSessions" => matches!(
            input.get("provider").and_then(Value::as_str),
            Some("claude" | "codex")
        ),
        // `initialCommand` is `z.string().trim().min(1)`.
        "getOrCreate" => {
            is_string("workspaceId")
                && agent("agentId", true)
                && definition()
                && optional_string(input, "cwd").is_ok()
                && optional_string(input, "initialCommand")
                    .is_ok_and(|c| c.is_none_or(|c| !crate::js::trim(&c).is_empty()))
        }
        _ => false,
    }
}

/// `notifications.hook`, public: the agents' hook scripts post to it.
pub(super) async fn notification_hook(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    // zod's `.optional()` refuses a null where serde reads none.
    let nested_null = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_object)
            .is_some_and(|m| m.values().any(Value::is_null))
    };
    if input.values().any(Value::is_null) || nested_null("agent") || nested_null("subagent") {
        return Answer::Refused;
    }
    let Ok(input) = serde_json::from_value::<hook::HookInput>(Value::Object(input)) else {
        return Answer::Refused;
    };
    if input.check().is_err() {
        return Answer::Refused;
    }
    let effects = HookEffects {
        layer: layer.effects(),
        capture: ctx.home.clone().map(|home| (home, ctx.usage.clone())),
    };
    match hook::hook(&layer.store, input, &effects).await {
        Ok(outcome) => value(outcome),
        Err(e) => internal(format!("{e:#}"), &call.path),
    }
}

/// The layer's hook effects, with the session account captured here (7-11c); a case the port
/// does not model has none.
struct HookEffects<'a> {
    layer: &'a dyn hook::Effects,
    /// `os.homedir()` and the usage reads' environment.
    capture: Option<(String, super::usage::Env)>,
}

impl hook::Effects for HookEffects<'_> {
    fn capture_account(
        &self,
        agent: Option<&str>,
        profile: &str,
        api_key: bool,
    ) -> futures_util::future::BoxFuture<'static, Option<Value>> {
        // Not polled unless this host cannot answer.
        let original = self.layer.capture_account(agent, profile, api_key);
        let Some((home, env)) = self.capture.clone() else {
            return original;
        };
        let (agent, profile) = (agent.map(str::to_owned), profile.to_owned());
        Box::pin(async move {
            let here = tokio::task::spawn_blocking(move || {
                super::usage::capture_session_account(
                    agent.as_deref(),
                    &profile,
                    api_key,
                    &home,
                    &env,
                )
            })
            .await
            .ok()
            .flatten();
            match here {
                Some(account) => account,
                None => original.await,
            }
        })
    }

    fn bindings_changed(&self, workspace: &str, at: i64) {
        self.layer.bindings_changed(workspace, at);
    }

    fn lifecycle(&self, event: hook::Lifecycle) {
        self.layer.lifecycle(event);
    }
}

pub(super) async fn ports_get_all(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Refused;
    };
    let ids: Option<Vec<String>> = input
        .get("workspaceIds")
        .and_then(Value::as_array)
        .filter(|ids| !ids.is_empty())
        .and_then(|ids| {
            ids.iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect()
        });
    let Some(ids) = ids else {
        return Answer::Refused;
    };
    let wanted = ids.clone();
    let roots: HashMap<String, PathBuf> = read_db(&ctx, move |c| {
        let mut select = c.prepare("select worktree_path from workspaces where id = ?1")?;
        let mut roots = HashMap::new();
        for id in wanted {
            if let Some(path) = select
                .query_row([&id], |r| r.get::<_, String>(0))
                .optional()?
            {
                roots.insert(id, PathBuf::from(path));
            }
        }
        Ok(roots)
    })
    .await
    .unwrap_or_default();
    value(layer.ports.get_all(&ids, |id| roots.get(id).cloned()))
}

pub(super) async fn ports_kill(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some((input, terminal, workspace))) = (layer(&ctx), target(&call)) else {
        return Answer::Refused;
    };
    let Some(port) = input
        .get("port")
        .and_then(positive_int)
        .and_then(|p| u16::try_from(p).ok())
    else {
        return Answer::Refused;
    };
    value(layer.ports.kill_port(&terminal, &workspace, port).await)
}

#[cfg(test)]
mod tests;
