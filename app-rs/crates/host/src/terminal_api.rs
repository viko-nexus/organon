//! `POST /next/terminals/{action}`: the terminal layer for host-service's own callers (phase 13,
//! 6-4d-4b-2), while it still runs workspace setup and teardown, `agents.create`, the resume
//! paths, page watch and the chat bridge. Each action answers what the host-service function of
//! the same name returns, so a caller there keeps its code. It goes when host-service retires.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::terminal::{CreateOptions, ErrorKind, TerminalError};
use crate::terminal_agents::{Binding, Event, matches_agent_binding};
use crate::terminal_layer::TerminalLayer;

/// A refused input: the caller sent what host-service's own function would not take.
#[derive(Debug, PartialEq)]
pub struct BadInput(pub String);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create {
    terminal_id: String,
    workspace_id: String,
    initial_command: Option<String>,
    cwd: Option<String>,
    colors: Option<Value>,
    theme_type: Option<String>,
    listed: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    terminal_id: String,
    #[serde(default)]
    workspace_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Run {
    pub(crate) terminal_id: String,
    pub(crate) workspace_id: String,
    pub(crate) initial_command: String,
    pub(crate) cwd: Option<String>,
    pub(crate) timeout_ms: u64,
}

/// The output `runTeardown` keeps.
const OUTPUT_TAIL_BYTES: usize = 4096;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    workspace_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    workspace_id: Option<String>,
    /// `listTerminalSessions` lists exited sessions unless told not to.
    #[serde(default = "yes")]
    include_exited: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendAgent {
    terminal_id: String,
    workspace_id: String,
    text: String,
    #[serde(default)]
    submit: bool,
    expected_agent: Option<Binding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordEvent {
    terminal_id: String,
    workspace_id: String,
    event_type: String,
    agent_id: Option<String>,
    agent_session_id: Option<String>,
    definition_id: Option<String>,
    launch_id: Option<String>,
    account: Option<Value>,
    occurred_at: i64,
    /// A chat's event, for the copy of the chats host-service runs.
    chat_session_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateChat {
    terminal_id: String,
    #[serde(default, deserialize_with = "present")]
    account: Option<Option<Value>>,
    background_tasks: Option<Vec<Value>>,
    queued_prompts: Option<i64>,
}

/// A key given as `null` is `Some(None)`; a missing key stays `None`.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Value>>, D::Error> {
    Option::<Value>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FindActive {
    workspace_id: String,
    agent_id: String,
    definition_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortsUpsert {
    terminal_id: String,
    workspace_id: String,
    pid: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortsHint {
    terminal_id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortsChat {
    terminal_id: String,
    chat: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Labels {
    workspace_id: Option<String>,
}

fn read<T: for<'de> Deserialize<'de>>(input: Value) -> Result<T, BadInput> {
    serde_json::from_value(input).map_err(|e| BadInput(e.to_string()))
}

fn internal(error: impl std::fmt::Display) -> Value {
    serde_json::to_value(TerminalError {
        kind: ErrorKind::TerminalStartFailed,
        error: error.to_string(),
        transient: false,
        input_staged: false,
    })
    .unwrap_or_default()
}

/// Runs `action`. `None` for an action this host does not know.
pub async fn handle(
    layer: &TerminalLayer,
    action: &str,
    input: Value,
) -> Option<Result<Value, BadInput>> {
    let store = &layer.store;
    let ok = json!({ "ok": true });
    Some(match action {
        "create" => create(layer, input).await,
        "run" => match read::<Run>(input) {
            Ok(r) => Ok(run(layer, r).await),
            Err(e) => Err(e),
        },
        "dispose" => read::<Target>(input).map(|t| {
            layer.terminals.dispose(&t.terminal_id);
            ok
        }),
        "disposeAndWait" => match read::<Target>(input) {
            Ok(t) => Ok(json!(
                layer.terminals.dispose_and_wait(&t.terminal_id).await
            )),
            Err(e) => Err(e),
        },
        "disposeWorkspace" => match read::<Workspace>(input) {
            Ok(w) => {
                let (terminated, failed) = layer.terminals.dispose_workspace(&w.workspace_id).await;
                Ok(json!({ "terminated": terminated, "failed": failed }))
            }
            Err(e) => Err(e),
        },
        "list" => read::<List>(input).map(|l| {
            json!(
                layer
                    .terminals
                    .list(l.workspace_id.as_deref(), l.include_exited)
            )
        }),
        "alive" => match read::<Target>(input) {
            Ok(t) => {
                let session = layer
                    .terminals
                    .get_or_adopt(&t.terminal_id, &t.workspace_id)
                    .await;
                Ok(json!({ "alive": session.is_ok_and(|s| !s.exited()) }))
            }
            Err(e) => Err(e),
        },
        "sendAgent" => match read::<SendAgent>(input) {
            Ok(send) => Ok(match send_agent(layer, send).await {
                Ok(()) => json!({ "success": true }),
                Err(failure) => json!(failure),
            }),
            Err(e) => Err(e),
        },
        "recordEvent" => read::<RecordEvent>(input).map(|r| {
            let chat = r.chat_session_id.clone();
            let event = Event {
                launch_id: r.launch_id,
                account: r.account,
                terminal_id: r.terminal_id,
                workspace_id: r.workspace_id,
                event_type: r.event_type,
                agent_id: r.agent_id,
                agent_session_id: r.agent_session_id,
                definition_id: r.definition_id,
                occurred_at: r.occurred_at,
            };
            match chat {
                Some(chat) => {
                    store.record_chat_event(event, &chat);
                    ok
                }
                None => store.record_event(event).map_or_else(internal, |()| ok),
            }
        }),
        "updateChat" => read::<UpdateChat>(input).map(|u| {
            store.update_chat(
                &u.terminal_id,
                u.account,
                u.background_tasks,
                u.queued_prompts,
            );
            ok
        }),
        "endChat" => read::<Target>(input).map(|t| {
            store.end_chat(&t.terminal_id);
            ok
        }),
        "markDisposed" => read::<Target>(input).map(|t| {
            store
                .mark_terminal_disposed(&t.terminal_id)
                .map_or_else(internal, |()| ok)
        }),
        "markExited" => read::<Target>(input).map(|t| {
            store
                .mark_terminal_exited(&t.terminal_id)
                .map_or_else(internal, |()| ok)
        }),
        "findActive" => read::<FindActive>(input).map(|f| {
            store
                .find_active(&f.workspace_id, &f.agent_id, f.definition_id.as_deref())
                .map_or_else(internal, |binding| json!({ "binding": binding }))
        }),
        "portsUpsert" => read::<PortsUpsert>(input).map(|p| {
            layer
                .ports
                .upsert_session(&p.terminal_id, &p.workspace_id, p.pid);
            ok
        }),
        "portsUnregister" => read::<Target>(input).map(|t| {
            layer.ports.unregister_session(&t.terminal_id);
            ok
        }),
        "portsHint" => read::<PortsHint>(input).map(|h| {
            layer.ports.check_output_for_hint(&h.terminal_id, &h.text);
            ok
        }),
        "portsChat" => read::<PortsChat>(input).map(|c| {
            layer.ports.set_chat_terminal(&c.terminal_id, c.chat);
            ok
        }),
        "invalidateLabels" => read::<Labels>(input).map(|l| {
            layer.ports.invalidate_labels(l.workspace_id.as_deref());
            ok
        }),
        _ => return None,
    })
}

/// `createTerminalSessionInternal`: `{terminalId, status}`, or the failure as it returns one.
async fn create(layer: &TerminalLayer, input: Value) -> Result<Value, BadInput> {
    let c = read::<Create>(input)?;
    let mut opts = CreateOptions::new(&c.terminal_id, &c.workspace_id);
    opts.initial_command = c.initial_command;
    opts.cwd = c.cwd;
    opts.colors = c.colors;
    opts.theme_type = crate::terminal::routes::theme(c.theme_type.as_deref());
    if let Some(listed) = c.listed {
        opts.listed = listed;
    }
    Ok(match layer.terminals.create(opts).await {
        Ok(session) => json!({ "terminalId": session.terminal_id, "status": "active" }),
        Err(failure) => json!(failure),
    })
}

/// `runTeardown`'s session: a hidden terminal runs the command to its end, or is killed at
/// `timeout_ms`; the answer has its exit code and the end of its output.
pub(crate) async fn run(layer: &TerminalLayer, r: Run) -> Value {
    let mut opts = CreateOptions::new(&r.terminal_id, &r.workspace_id);
    opts.initial_command = Some(r.initial_command);
    opts.cwd = r.cwd;
    opts.listed = false;
    let session = match layer.terminals.create(opts).await {
        Ok(session) => session,
        Err(failure) => return json!(failure),
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(r.timeout_ms);
    while !session.exited() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let timed_out = !session.exited();
    let output = String::from_utf8_lossy(&session.retained()).into_owned();
    let mut start = output.len().saturating_sub(OUTPUT_TAIL_BYTES);
    while !output.is_char_boundary(start) {
        start += 1;
    }
    let exit_code = session.exited().then(|| session.summary().exit_code);
    layer.terminals.dispose_and_wait(&r.terminal_id).await;
    // shortcut: the signal is not kept on the session, so a killed command reports none; add it
    // if a caller ever branches on it.
    json!({
        "exitCode": exit_code,
        "signal": null,
        "timedOut": timed_out,
        "output": &output[start..],
    })
}

/// `sendAgentMessage`: to the agent `expected_agent` names, or the one the store holds.
async fn send_agent(layer: &TerminalLayer, send: SendAgent) -> Result<(), TerminalError> {
    let not_active = |error: &str| TerminalError {
        kind: ErrorKind::SessionNotActive,
        error: error.into(),
        transient: false,
        input_staged: false,
    };
    let terminal = send.terminal_id.as_str();
    let current = || layer.store.get(terminal).ok().flatten();
    let binding = send.expected_agent.or_else(current);
    let Some(binding) = binding.filter(|b| b.terminal_id == terminal && b.ended_at.is_none())
    else {
        return Err(not_active("No agent is running in this terminal"));
    };
    if binding.workspace_id != send.workspace_id {
        return Err(TerminalError {
            kind: ErrorKind::SessionWrongWorkspace,
            ..not_active("Agent does not belong to this workspace")
        });
    }
    if !matches_agent_binding(current().as_ref(), &binding) {
        return Err(not_active("No agent is running in this terminal"));
    }
    layer
        .terminals
        .write_agent_message(
            terminal,
            &send.workspace_id,
            &send.text,
            send.submit,
            || matches_agent_binding(current().as_ref(), &binding),
        )
        .await
}
