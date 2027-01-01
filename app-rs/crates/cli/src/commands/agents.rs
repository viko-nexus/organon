//! `organon agents list`, `read` and `explain` (commands/agents/).

use organon_host_client::CliError;
use serde_json::{Value, json};

use super::status::distance_strict;
use super::target::{self, field, text};
use super::terminals::workspace_options;
use crate::context::now_ms;
use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

const TERMINAL: &str = "Terminal ID the agent runs in (the sessionId `agents create` returned)";

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command("list", "List agents configured on a host")
            .opt(Opt::string("host").desc("Target host machineId (required unless --local)"))
            .opt(Opt::boolean("local").desc("Target this machine (required unless --host)")),
        workspace_options(Cmd::command(
            "read",
            "Read an agent's own transcript, beyond the screen `terminals read` returns",
        ))
        .opt(Opt::string("terminal").required().desc(TERMINAL)),
        workspace_options(Cmd::command(
            "explain",
            "Explain why an agent shows as starting, working, blocked, idle or exited",
        ))
        .opt(Opt::string("terminal").required().desc(TERMINAL)),
    ]
}

/// `agentRunState` (shared/agent-status.ts): a turn's state as scripts see it.
pub fn run_state(last_event_type: &str) -> &'static str {
    match last_event_type {
        "Attached" => "starting",
        "Start" => "working",
        "PermissionRequest" => "blocked",
        _ => "idle",
    }
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    // `requireHostTarget`.
    let Some(host_id) = scope.host_filter(invocation)?.filter(|h| !h.is_empty()) else {
        return Err(CliError::new(
            "Target host required",
            Some("Pass --local for this machine, or --host <id> for a specific host."),
        )
        .into());
    };
    let host = scope.target(&host_id).await?;
    let data = host
        .client
        .query("settings.agentConfigs.list", None, None)
        .await?
        .unwrap_or(Value::Null);
    let text = table(
        &data,
        &["label", "presetId", "command", "id"],
        &["LABEL", "PRESET", "COMMAND", "ID"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

pub async fn read(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = invocation.string("workspace").unwrap_or_default();
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let input = json!({ "workspaceId": workspace, "terminalId": invocation.string("terminal") });
    let transcript = host
        .client
        .query("terminalAgents.transcript", Some(&input), None)
        .await?
        .filter(|t| !t.is_null());
    let Some(transcript) = transcript else {
        return Err(CliError::new(
            "No transcript for that terminal",
            Some("Its agent either keeps none where Organon can read it, or the terminal is not an agent's"),
        )
        .into());
    };
    let message = text(&transcript, "text").map(str::to_owned);
    Ok(Outcome::Data {
        data: Some(transcript),
        message,
    })
}

pub async fn explain(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = invocation.string("workspace").unwrap_or_default();
    let terminal = invocation.string("terminal").unwrap_or_default();
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let client = &host.client;
    let by_workspace = json!({ "workspaceId": workspace });
    let reference = json!({ "workspaceId": workspace, "terminalId": terminal });
    let (live, terminals, running) = tokio::join!(
        client.query("terminalAgents.listByWorkspace", Some(&by_workspace), None),
        client.query("terminal.list", Some(&by_workspace), None),
        client.query("terminal.hasRunningProcess", Some(&reference), None),
    );
    let live = live?.unwrap_or(Value::Null);
    let terminals = terminals?.unwrap_or(Value::Null);
    // `.then((r) => r.running).catch(() => null)`: only `false` says nothing runs.
    let process_running = running
        .ok()
        .map(|r| r.unwrap_or(Value::Null).get("running") != Some(&Value::Bool(false)));
    let mut binding = live
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| text(row, "terminalId") == Some(terminal))
        .cloned();
    if binding.is_none() {
        // The saved row is only needed for a session that has ended.
        binding = match client
            .query("terminalAgents.get", Some(&reference), None)
            .await
        {
            Ok(row) => row.filter(|r| !r.is_null()),
            Err(error) => {
                let failure = Failure::Trpc(error);
                if !target::no_procedure(&failure, "terminalAgents.get") {
                    return Err(failure);
                }
                None
            }
        };
    }
    let alive = terminals["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|s| text(s, "terminalId") == Some(terminal));
    let explanation = explain_agent(binding.as_ref(), alive, process_running, now_ms());
    let mut data = json!({ "terminalId": terminal });
    for (key, value) in explanation.as_object().into_iter().flatten() {
        data[key] = value.clone();
    }
    let last = |key: &str| {
        binding
            .as_ref()
            .and_then(|b| field(b, key))
            .cloned()
            .unwrap_or(Value::Null)
    };
    data["lastEventType"] = last("lastEventType");
    data["lastEventAt"] = last("lastEventAt");
    let mut lines = vec![
        explanation["headline"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        format!(
            "Why: {}.",
            explanation["because"].as_str().unwrap_or_default()
        ),
    ];
    lines.extend(
        explanation["details"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d.as_str().map(str::to_owned)),
    );
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(lines.join("\n")),
    })
}

const UNCHECKED: &str = "The host could not say whether a process is running in the terminal.";

fn event_meaning(event: &str) -> &'static str {
    match event {
        "Start" => "a turn is in progress (a prompt was submitted or a tool just ran)",
        "PermissionRequest" => "it asked for permission to run a tool and is waiting on you",
        // Organon also records an interrupt as Stop, since agents send no hook for it.
        "Stop" => "its turn ended: it finished, or it was interrupted",
        "Failed" => "its turn failed",
        "Attached" => "it launched and has not been given a prompt yet",
        _ => "no turn is in progress",
    }
}

fn end_meaning(reason: &str) -> &'static str {
    match reason {
        "detached" => "the agent ended its own session (for example /exit)",
        "terminal-exited" => {
            "the terminal died under it (crash, kill or restart); it can be resumed"
        }
        "disposed" => "the terminal was closed on purpose",
        "resumed" => "it was resumed in another terminal",
        _ => "the agent's session ended",
    }
}

fn ms(value: Option<&Value>) -> i64 {
    value.and_then(Value::as_f64).unwrap_or_default() as i64
}

/// `explainAgent` (explain-agent.ts): why `agents wait` and `panes list` show the state they do.
/// `process_running` is `None` when the host could not say.
fn explain_agent(
    binding: Option<&Value>,
    terminal_alive: bool,
    process_running: Option<bool>,
    now: i64,
) -> Value {
    let ago = |at: i64| format!("{} ago", distance_strict(now - at));
    let unchecked: Vec<&str> = if process_running.is_none() {
        vec![UNCHECKED]
    } else {
        Vec::new()
    };
    let explained = |state: &str,
                     agent: Option<&str>,
                     headline: &str,
                     because: &str,
                     details: Vec<String>| {
        json!({ "state": state, "agentId": agent, "headline": headline, "because": because, "details": details })
    };
    let owned = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let Some(binding) = binding else {
        if !terminal_alive {
            return explained(
                "none",
                None,
                "No such terminal running.",
                "there is no live terminal with this id and no agent was ever recorded for it. Check the id with `organon terminals list`",
                Vec::new(),
            );
        }
        if process_running == Some(false) {
            return explained(
                "none",
                None,
                "No agent in this terminal.",
                "the terminal is a plain shell with nothing running in it",
                Vec::new(),
            );
        }
        return explained(
            "starting",
            None,
            "No agent hook from this terminal yet.",
            "something may be running in the terminal, but no agent hook has reached Organon. It is a program that is not an agent, an agent still starting, or an agent whose hooks are not installed",
            owned(&unchecked),
        );
    };
    let agent = text(binding, "agentId").unwrap_or_default();
    if let Some(ended) = field(binding, "endedAt") {
        let reason = end_meaning(text(binding, "endReason").unwrap_or_default());
        let ended = format!("{agent} ended {} because {reason}", ago(ms(Some(ended))));
        if process_running == Some(false) {
            return explained(
                "exited",
                Some(agent),
                &format!("{agent} has exited."),
                &ended,
                Vec::new(),
            );
        }
        return explained(
            "starting",
            None,
            "No agent hook from this terminal yet.",
            &format!(
                "{ended}. Something may be running in the terminal now, and it has not sent a hook"
            ),
            owned(&unchecked),
        );
    }
    let event = text(binding, "lastEventType").unwrap_or_default();
    let state = run_state(event);
    let mut details = vec![format!(
        "The last hook arrived {}; the session started {}.",
        ago(ms(binding.get("lastEventAt"))),
        ago(ms(binding.get("startedAt")))
    )];
    for subagent in binding["subagents"].as_array().into_iter().flatten() {
        details.push(format!(
            "Subagent {} running for {}.",
            text(subagent, "agentType").unwrap_or("task"),
            distance_strict(now - ms(subagent.get("startedAt")))
        ));
    }
    if crate::output::truthy(binding.get("queuedPrompts")) {
        details.push(format!(
            "{} prompt(s) queued behind this turn.",
            crate::output::js_string(&binding["queuedPrompts"])
        ));
    }
    if state == "working" {
        details.push("Agents send no hook for an interrupt. Organon clears this state when the interrupt comes through Organon; one typed elsewhere can leave it working.".into());
    }
    explained(
        state,
        Some(agent),
        &format!("{agent} is {state}."),
        &format!(
            "its recorded event is {event}, which means {}",
            event_meaning(event)
        ),
        details,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_767_225_600_000;

    #[test]
    fn explains_as_explain_agent_does() {
        let none = explain_agent(None, false, Some(true), NOW);
        assert_eq!(none["state"], "none");
        assert_eq!(none["headline"], "No such terminal running.");
        let shell = explain_agent(None, true, Some(false), NOW);
        assert_eq!(shell["headline"], "No agent in this terminal.");
        let unknown = explain_agent(None, true, None, NOW);
        assert_eq!(unknown["state"], "starting");
        assert_eq!(unknown["details"], json!([UNCHECKED]));

        let working = json!({
            "agentId": "claude", "lastEventType": "Start", "lastEventAt": NOW - 30_000,
            "startedAt": NOW - 7_200_000, "subagents": [{ "startedAt": NOW - 90_000 }],
            "queuedPrompts": 2,
        });
        let out = explain_agent(Some(&working), true, Some(true), NOW);
        assert_eq!(out["headline"], "claude is working.");
        assert_eq!(
            out["because"],
            "its recorded event is Start, which means a turn is in progress (a prompt was submitted or a tool just ran)"
        );
        assert_eq!(
            out["details"][0],
            "The last hook arrived 30 seconds ago; the session started 2 hours ago."
        );
        assert_eq!(out["details"][1], "Subagent task running for 2 minutes.");
        assert_eq!(out["details"][2], "2 prompt(s) queued behind this turn.");
        assert_eq!(out["details"].as_array().unwrap().len(), 4);

        let ended = json!({
            "agentId": "codex", "lastEventType": "Stop", "lastEventAt": NOW,
            "startedAt": NOW, "endedAt": NOW - 60_000, "endReason": "disposed",
        });
        let out = explain_agent(Some(&ended), true, Some(false), NOW);
        assert_eq!(out["state"], "exited");
        assert_eq!(
            out["because"],
            "codex ended 1 minute ago because the terminal was closed on purpose"
        );
        let out = explain_agent(Some(&ended), true, None, NOW);
        assert_eq!(out["agentId"], Value::Null);
        assert_eq!(out["details"], json!([UNCHECKED]));
    }
}
