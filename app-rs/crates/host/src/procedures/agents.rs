//! `agents.run` (phase 13, 6-4e-2b and R2), host-service's `runAgentInWorkspace`
//! (trpc/router/agents/agents.ts), answered only with `ORGANON_NEXT_AGENTS_RUN=1` and the
//! terminal layer running. The prompt goes into the agent or the chat a caller's
//! `continueTerminalId` still runs; else a session workspace's folder is trusted first, and a
//! chat starts here (`surface: "chat"`) or a new terminal starts the agent with
//! [`crate::terminal_agents::launch`]. Input zod would refuse goes to the original.
//!
//! [`resume`] holds the `terminalAgents` writes that launch through it (6-4e-2c).

mod resume;

use std::sync::Arc;

use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::terminals::{self, colors, error, internal, layer, terminal_error, value};
use super::{Answer, Ctx, input, read_db};
use crate::terminal::{CreateOptions, sanitize_prompt_for_pty};
use crate::terminal_agents::launch::{self, LaunchInput, Places, Refused};
use crate::terminal_agents::persistence::{self, AgentConfig};
use crate::terminal_agents::{Binding, Event, ListFilter};
use crate::terminal_layer::TerminalLayer;
use crate::trpc::Call;

pub(super) fn answers(path: &str, ctx: &Ctx) -> bool {
    let on = match path {
        "agents.run" => ctx.next_agents_run,
        "terminalAgents.resume"
        | "terminalAgents.getOrCreate"
        | "terminalAgents.accountRestartCandidates"
        | "terminalAgents.restartAccountSessions" => ctx.next_agent_resume,
        _ => false,
    };
    on && ctx.db_path.is_some() && layer(ctx).is_some()
}

/// `agents.run`'s input, as zod reads it.
#[derive(Default)]
pub(super) struct Run {
    pub workspace: String,
    pub colors: Option<Value>,
    pub agent: String,
    pub prompt: String,
    pub attachments: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
    pub resume: Option<String>,
    pub fork: Option<String>,
    pub continue_terminal: Option<String>,
    pub chat: bool,
    /// Not in the schema, so zod drops it: a create's first launch's checked Fast mode pick.
    pub fast: Option<String>,
}

/// `z.string().min(1).optional()`.
fn non_empty(input: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

fn read(input: &Map<String, Value>) -> Result<Run, ()> {
    let workspace = match input.get("workspaceId") {
        Some(Value::String(id)) if super::config::is_uuid(id) => id.clone(),
        _ => return Err(()),
    };
    let attachments = match input.get("attachmentIds") {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids
            .iter()
            .map(|id| match id {
                Value::String(id) if super::config::is_uuid(id) => Ok(id.clone()),
                _ => Err(()),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(()),
    };
    let chat = match input.get("surface").map(Value::as_str) {
        None => false,
        Some(Some("terminal")) => false,
        Some(Some("chat")) => true,
        Some(_) => return Err(()),
    };
    Ok(Run {
        workspace,
        colors: input
            .get("colors")
            .map(|c| colors(c).ok_or(()))
            .transpose()?,
        agent: non_empty(input, "agent")?.ok_or(())?,
        prompt: match input.get("prompt") {
            None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(_) => return Err(()),
        },
        attachments,
        model: non_empty(input, "model")?,
        effort: non_empty(input, "effort")?,
        mode: non_empty(input, "mode")?,
        resume: non_empty(input, "resumeSessionId")?,
        fork: non_empty(input, "forkSessionId")?,
        continue_terminal: non_empty(input, "continueTerminalId")?,
        chat,
        fast: None,
    })
}

/// One of a create's first launches (`dispatchSugarAgents`), with its checked Fast mode pick.
/// `None` when zod refuses it.
pub(super) async fn run_launch(
    ctx: &Ctx,
    native: Option<Arc<crate::native_chat::NativeChat>>,
    workspace: &str,
    mut launch: Map<String, Value>,
) -> Option<Result<Answer, super::sessions::Failed>> {
    let layer = layer(ctx)?;
    let fast = match launch.remove("fast") {
        None => None,
        Some(Value::String(fast)) if !fast.is_empty() => Some(fast),
        Some(_) => return None,
    };
    // `agentLaunchSchema` takes an empty model, effort or mode, which the launch then ignores.
    launch.retain(|key, value| {
        !(matches!(key.as_str(), "model" | "effort" | "mode") && value.as_str() == Some(""))
    });
    launch.insert("workspaceId".into(), json!(workspace));
    let mut run = read(&launch).ok()?;
    run.fast = fast;
    let call = Call {
        path: "agents.run".into(),
        input: Some(json!({ "json": launch })),
    };
    Some(run_agent(ctx, &layer, native, run, &call, false).await)
}

pub(super) async fn run(
    ctx: Ctx,
    call: Call,
    native: Option<Arc<crate::native_chat::NativeChat>>,
) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Original;
    };
    if let Some(action) = call.path.strip_prefix("terminalAgents.") {
        return resume::run(ctx, layer, action, input, &call.path).await;
    }
    let Ok(run) = read(&input) else {
        return Answer::Original;
    };
    run_agent(&ctx, &layer, native, run, &call, true)
        .await
        .unwrap_or_else(|failed| failed.answer)
}

/// `runAgentInWorkspace` for `run`. `check_model` is off for a create's first launches, whose
/// live picks the create checked. `Err` for a chat that failed, and whether it runs.
pub(super) async fn run_agent(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    native: Option<Arc<crate::native_chat::NativeChat>>,
    run: Run,
    call: &Call,
    check_model: bool,
) -> Result<Answer, super::sessions::Failed> {
    let path = call.path.as_str();
    let session_workspace = match check_workspace(ctx, &run.workspace, path).await {
        Ok(no_project) => no_project,
        Err(answer) => return Ok(answer),
    };
    // Ahead of the launch: continuing costs no terminal and no trust seeding.
    if let Some(terminal) = run.continue_terminal.clone() {
        let chat = match layer.store.has_chat(&terminal) {
            true => continue_chat(ctx, layer, native.as_ref(), &run, &terminal).await,
            false => None,
        };
        match chat {
            Some(Some(answer)) => return Ok(answer),
            Some(None) => {}
            // shortcut: a send that fails after typing, followed by a launch only the original
            // can build (an unreadable account pointer or instructions), types the prompt twice;
            // both need a failure first.
            None => {
                if let Some(answer) = continue_agent(ctx, layer, &run, &terminal, path).await {
                    return Ok(answer);
                }
            }
        }
    }
    if session_workspace {
        let agent = run.agent.clone();
        let config = read_db(ctx, move |c| persistence::resolve_agent_config(c, &agent)).await;
        if let Some(Some(config)) = config {
            super::sessions::trust_session_folder(ctx, &run.workspace, &config).await;
        }
    }
    if run.chat && run.resume.is_none() && run.fork.is_none() {
        let target = super::sessions::chat_target(
            ctx,
            &run.agent,
            (run.model.as_deref(), run.mode.as_deref()),
            &run.attachments,
            check_model,
            call,
        )
        .await?;
        if let Some(target) = target {
            let command = crate::js::random_uuid().ok_or_else(|| internal("no random id", path))?;
            let start = super::sessions::StartChat {
                workspace: &run.workspace,
                command: &command,
                prompt: &run.prompt,
                model: run.model.as_deref(),
                effort: run.effort.as_deref(),
                mode: run.mode.as_deref(),
                resume: None,
                fast: run.fast.clone(),
            };
            let chat = super::sessions::start_chat(native, &target, start, call).await?;
            return Ok(value(super::sessions::launched_chat(&chat, target.harness)));
        }
    }
    Ok(match launch_terminal_agent(ctx, layer, run, path).await {
        Ok(launched) => value(json!({
            "kind": "terminal",
            "sessionId": launched.terminal,
            "label": launched.label,
        })),
        Err(answer) => answer,
    })
}

/// The workspace `runAgentInWorkspace` starts with, before anything is typed or launched: whether
/// it is a session workspace (no project).
async fn check_workspace(ctx: &Ctx, workspace: &str, path: &str) -> Result<bool, Answer> {
    let id = workspace.to_owned();
    // A tombstoned (archived) row is gone for agent launches.
    let found = read_db(ctx, move |c| {
        c.query_row(
            "select project_id is null from workspaces where id = ?1 and archived_at is null",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .optional()
    })
    .await;
    match found {
        None => Err(internal("the host database is not readable", path)),
        Some(None) => Err(error(
            "NOT_FOUND",
            &format!("Workspace {workspace} not found on this host — it may have been deleted."),
            path,
        )),
        Some(Some(no_project)) => Ok(no_project),
    }
}

/// `chatContinuationTarget`: the chat `run.continue_terminal` holds and the label of the agent
/// it runs, when the prompt may go on in it. A chat this host runs, in this workspace, of this
/// agent; a launch choice or an empty prompt needs a new start.
pub(super) async fn chat_continuation(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    run: &Run,
) -> Option<(String, String)> {
    let config = continuation_config(ctx, run).await?;
    let binding = layer.store.get_chat(run.continue_terminal.as_deref()?)?;
    let chat = binding.chat_session_id.clone()?;
    if !crate::chat_journal::rust_owned(&chat) || binding.workspace_id != run.workspace {
        return None;
    }
    binding_runs(ctx, &binding, &config)
        .await?
        .then_some((chat, config.label))
}

/// `continueAgent` for a terminal that holds a chat: the prompt sent to the chat, as
/// `sendToAgent` sends it. `None` when it is no target, `Some(None)` when the send failed and a
/// launch goes ahead.
async fn continue_chat(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    native: Option<&Arc<crate::native_chat::NativeChat>>,
    run: &Run,
    terminal: &str,
) -> Option<Option<Answer>> {
    let (chat, label) = chat_continuation(ctx, layer, run).await?;
    let Some(native) = native else {
        return Some(None);
    };
    let message = json!({"workspaceId":run.workspace,"sessionId":chat,"prompt":run.prompt});
    let sent = crate::front_door::native_sessions_command(native, "prompt", &message).await;
    Some(sent.ok().map(|_| {
        value(json!({
            "kind": "terminal",
            "sessionId": terminal,
            "label": label,
            "chatSessionId": chat,
        }))
    }))
}

/// `continuationConfig`: a running agent cannot honour an empty prompt or a launch choice.
async fn continuation_config(ctx: &Ctx, run: &Run) -> Option<AgentConfig> {
    if run.continue_terminal.is_none()
        || crate::js::trim(&sanitize_prompt_for_pty(&run.prompt)).is_empty()
        || run.model.is_some()
        || run.effort.is_some()
        || run.mode.is_some()
        || run.resume.is_some()
        || run.fork.is_some()
        || !run.attachments.is_empty()
    {
        return None;
    }
    let agent = run.agent.clone();
    read_db(ctx, move |c| persistence::resolve_agent_config(c, &agent))
        .await
        .flatten()
}

/// `bindingRunsConfig`: resolved on both sides, so a preset and the instance it resolved to
/// match. `None` when the database cannot be read.
async fn binding_runs(ctx: &Ctx, binding: &Binding, config: &AgentConfig) -> Option<bool> {
    match binding.definition_id.clone() {
        // The binding knows which instance it runs.
        Some(definition) => {
            let id = config.id.clone();
            read_db(ctx, move |c| {
                Ok(persistence::resolve_agent_config(c, &definition)?.map(|d| d.id) == Some(id))
            })
            .await
        }
        None => Some(binding_runs_binary(binding, config)),
    }
}

/// `continueAgent` for a terminal: the prompt delivered into the agent `terminal` still runs,
/// or `None` to launch as usual. A stale candidate costs nothing.
async fn continue_agent(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    run: &Run,
    terminal: &str,
    path: &str,
) -> Option<Answer> {
    let config = continuation_config(ctx, run).await?;
    let store = layer.store.clone();
    let (workspace, wanted) = (run.workspace.clone(), terminal.to_owned());
    let listed = tokio::task::spawn_blocking(move || {
        store
            .list_by_workspace(&workspace, &ListFilter::default())
            .map(|bindings| bindings.into_iter().find(|b| b.terminal_id == wanted))
    })
    .await;
    let binding = match listed {
        Ok(Ok(binding)) => binding?,
        Ok(Err(e)) => return Some(internal(format!("{e:#}"), path)),
        Err(e) => return Some(internal(e, path)),
    };
    if !binding_runs(ctx, &binding, &config).await? {
        return None;
    }
    terminals::send_agent_message(layer, terminal, &run.workspace, &run.prompt, true)
        .await
        .ok()?;
    Some(value(json!({
        "kind": "terminal",
        "sessionId": terminal,
        "label": config.label,
    })))
}

/// `bindingRunsConfig` for a binding that knows only the binary: `launchIdentity`, the id the
/// agent's hook reports once this config runs.
fn binding_runs_binary(binding: &Binding, config: &AgentConfig) -> bool {
    let identity = if super::agent_configs::is_builtin_agent(&config.preset_id) {
        config.preset_id.clone()
    } else {
        let command = crate::js::trim(&config.command)
            .split(crate::js::is_space)
            .next()
            .unwrap_or_default();
        let executable = command.rsplit(['\\', '/']).next().unwrap_or_default();
        Some(executable.to_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| config.preset_id.clone())
    };
    binding.agent_id == identity
}

/// The terminal a launch started and its agent's label.
struct Launched {
    terminal: String,
    label: String,
}

/// `runTerminalAgent`: the launch command, a new terminal that runs it, and a resumed session's
/// id bound to it at once (`bindResumedSession`).
async fn launch_terminal_agent(
    ctx: &Ctx,
    layer: &Arc<TerminalLayer>,
    run: Run,
    path: &str,
) -> Result<Launched, Answer> {
    let (Some(terminal), Some(random)) = (crate::js::random_uuid(), crate::js::random_uuid())
    else {
        return Err(internal("no random id", path));
    };
    let app_home = layer.app_home.clone();
    let home = layer.store.home().to_owned();
    let attachments = super::attachments::root(ctx);
    let instructions = if ctx.paths_not_unicode {
        None
    } else {
        ctx.host_manifest_dir().or_else(|| {
            ctx.app_home()
                .map(|home| crate::node_path::join(&[&home, "host", "standalone"]))
        })
    };
    let input = (
        run.workspace.clone(),
        run.agent.clone(),
        run.prompt.clone(),
        run.attachments.clone(),
        run.model.clone(),
        run.effort.clone(),
        run.mode.clone(),
        run.resume.clone(),
        run.fork.clone(),
    );
    let built = read_db(ctx, move |c| {
        let (workspace, agent, prompt, attachment_ids, model, effort, mode, resume, fork) = input;
        let preset = persistence::resolve_agent_config(c, &agent)?.map(|config| config.preset_id);
        let launched = launch::terminal_launch(
            c,
            &LaunchInput {
                workspace_id: &workspace,
                agent: &agent,
                prompt: &prompt,
                attachment_ids: &attachment_ids,
                model: model.as_deref(),
                effort: effort.as_deref(),
                mode: mode.as_deref(),
                resume_session_id: resume.as_deref(),
                fork_session_id: fork.as_deref(),
            },
            &Places {
                app_home: app_home.as_deref(),
                home: &home,
                attachments: attachments.as_deref(),
                instructions_dir: instructions.as_deref(),
                random_id: &random,
            },
        );
        Ok((launched, preset))
    })
    .await;
    let (launched, preset) =
        built.ok_or_else(|| internal("the host database is not readable", path))?;
    let launched = launched.map_err(|refused| match refused {
        Refused::Original => Answer::Original,
        Refused::NotFound(message) => error("NOT_FOUND", &message, path),
        Refused::BadRequest(message) => error("BAD_REQUEST", &message, path),
        Refused::Internal(message) => internal(message, path),
    })?;

    let mut opts = CreateOptions::new(&terminal, &run.workspace);
    opts.theme_type = crate::terminal::routes::theme(None);
    opts.colors = run.colors;
    opts.initial_command = Some(launched.full_command);
    let session = layer
        .terminals
        .create(opts)
        .await
        .map_err(|failure| terminal_error(&failure, path))?;
    let terminal = session.terminal_id.clone();

    // Harnesses differ on when they first report a session id; a resumed one keeps its id.
    if let (Some(resume), Some(preset)) = (run.resume, preset)
        && super::agent_configs::is_builtin_agent(&preset)
    {
        let store = layer.store.clone();
        let event = Event {
            launch_id: None,
            account: None,
            terminal_id: terminal.clone(),
            workspace_id: run.workspace.clone(),
            event_type: "Attached".into(),
            agent_id: Some(preset),
            agent_session_id: Some(resume),
            definition_id: None,
            occurred_at: crate::terminal::now(),
        };
        match tokio::task::spawn_blocking(move || store.record_event(event)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(internal(format!("{e:#}"), path)),
            Err(e) => return Err(internal(e, path)),
        }
    }
    Ok(Launched {
        terminal,
        label: launched.label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(agent: &str) -> Binding {
        Binding {
            terminal_id: "t1".into(),
            workspace_id: "w1".into(),
            agent_id: agent.into(),
            ..Binding::default()
        }
    }

    fn config(preset: &str, command: &str) -> AgentConfig {
        AgentConfig {
            id: "c1".into(),
            preset_id: preset.into(),
            label: "C".into(),
            command: command.into(),
            args: Vec::new(),
            prompt_transport: "argv".into(),
            prompt_args: Vec::new(),
            resume_args: Vec::new(),
            fork_args: Vec::new(),
            env: Vec::new(),
        }
    }

    #[test]
    fn a_binding_without_a_definition_runs_the_config_whose_binary_it_reports() {
        assert!(binding_runs_binary(
            &binding("claude"),
            &config("claude", "x")
        ));
        assert!(binding_runs_binary(
            &binding("claude"),
            &config("custom", "  /opt/bin/Claude --flag")
        ));
        assert!(!binding_runs_binary(
            &binding("codex"),
            &config("custom", "claude")
        ));
        assert!(binding_runs_binary(
            &binding("custom"),
            &config("custom", "   ")
        ));
    }

    #[test]
    fn input_zod_refuses_goes_to_the_original() {
        let ok = |v: Value| read(v.as_object().unwrap()).is_ok();
        let ws = "0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c11";
        assert!(ok(json!({"workspaceId": ws, "agent": "claude"})));
        assert!(ok(
            json!({"workspaceId": ws, "agent": "claude", "surface": "terminal",
            "attachmentIds": [ws], "prompt": ""})
        ));
        assert!(!ok(json!({"workspaceId": "w1", "agent": "claude"})));
        assert!(!ok(json!({"workspaceId": ws, "agent": ""})));
        assert!(!ok(
            json!({"workspaceId": ws, "agent": "claude", "model": ""})
        ));
        assert!(!ok(
            json!({"workspaceId": ws, "agent": "claude", "prompt": null})
        ));
        assert!(!ok(
            json!({"workspaceId": ws, "agent": "claude", "surface": "pane"})
        ));
        assert!(!ok(
            json!({"workspaceId": ws, "agent": "claude", "attachmentIds": ["x"]})
        ));
        assert!(!ok(
            json!({"workspaceId": ws, "agent": "claude", "colors": {}})
        ));
    }
}
