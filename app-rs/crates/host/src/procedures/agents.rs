//! `agents.run` for terminal agents (phase 13, 6-4e-2b), host-service's `runAgentInWorkspace`
//! (trpc/router/agents/agents.ts), answered only with `ORGANON_NEXT_AGENTS_RUN=1` and the
//! terminal layer running. The prompt goes into the agent a caller's `continueTerminalId` still
//! runs, or a new terminal starts the agent with [`crate::terminal_agents::launch`].
//!
//! Stay the original's: a chat (`surface: "chat"`, or a continued terminal that holds a chat),
//! which the chat runtime runs, and a session workspace (no project), whose folder the agent's
//! own trust store must first trust. Input zod would refuse goes to the original too.
//!
//! [`resume`] holds the `terminalAgents` writes that launch through it (6-4e-2c).

mod resume;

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
struct Run {
    workspace: String,
    colors: Option<Value>,
    agent: String,
    prompt: String,
    attachments: Vec<String>,
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    resume: Option<String>,
    fork: Option<String>,
    continue_terminal: Option<String>,
    chat: bool,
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
    })
}

pub(super) async fn run(ctx: Ctx, call: Call) -> Answer {
    let (Some(layer), Some(input)) = (layer(&ctx), input::object(&call)) else {
        return Answer::Original;
    };
    if let Some(action) = call.path.strip_prefix("terminalAgents.") {
        return resume::run(ctx, layer, action, input, &call.path).await;
    }
    let Ok(run) = read(&input) else {
        return Answer::Original;
    };
    if run.chat {
        return Answer::Original;
    }
    let path = call.path.as_str();
    if let Err(answer) = check_workspace(&ctx, &run.workspace, path).await {
        return answer;
    }
    if let Some(terminal) = run.continue_terminal.clone() {
        if layer.store.has_chat(&terminal) {
            return Answer::Original;
        }
        // shortcut: a send that fails after typing, followed by a launch only the original can
        // build (an unreadable account pointer or instructions), types the prompt twice; both
        // need a failure first.
        if let Some(answer) = continue_agent(&ctx, &layer, &run, &terminal, path).await {
            return answer;
        }
    }
    match launch_terminal_agent(&ctx, &layer, run, path).await {
        Ok(launched) => value(json!({
            "kind": "terminal",
            "sessionId": launched.terminal,
            "label": launched.label,
        })),
        Err(answer) => answer,
    }
}

/// The workspace `runAgentInWorkspace` starts with, before anything is typed or launched:
/// `Err(Answer::Original)` for a session workspace.
async fn check_workspace(ctx: &Ctx, workspace: &str, path: &str) -> Result<(), Answer> {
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
        // Ahead of the continue, so the original never sends a prompt Rust already typed.
        Some(Some(true)) => Err(Answer::Original),
        Some(Some(false)) => Ok(()),
    }
}

/// `continueAgent` for a terminal: the prompt delivered into the agent `terminal` still runs,
/// or `None` to launch as usual. A stale candidate costs nothing.
async fn continue_agent(
    ctx: &Ctx,
    layer: &std::sync::Arc<TerminalLayer>,
    run: &Run,
    terminal: &str,
    path: &str,
) -> Option<Answer> {
    // `continuationConfig`: a running agent cannot honour an empty prompt or a launch choice.
    if crate::js::trim(&sanitize_prompt_for_pty(&run.prompt)).is_empty()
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
    let config = read_db(ctx, move |c| persistence::resolve_agent_config(c, &agent))
        .await
        .flatten()?;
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
    let definition = binding.definition_id.clone();
    let runs = match definition {
        // The binding knows which instance it runs.
        Some(definition) => {
            let id = config.id.clone();
            read_db(ctx, move |c| {
                Ok(persistence::resolve_agent_config(c, &definition)?.map(|d| d.id) == Some(id))
            })
            .await?
        }
        None => binding_runs_binary(&binding, &config),
    };
    if !runs {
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
    layer: &std::sync::Arc<TerminalLayer>,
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
