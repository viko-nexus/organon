//! `organon snapshot` (commands/snapshot, lib/host-snapshot.ts).

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use serde_json::{Value, json};

use super::agents::run_state;
use super::panes::{format_agent, format_layout};
use super::target::{self, field, text};
use crate::output::{Outcome, js_string, truthy};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn spec() -> Cmd {
    Cmd::command(
        "snapshot",
        "One view of a host: every workspace, its terminals, the agent in each and its state, and the pane layout",
    )
    .opt(Opt::string("host").desc("Host to read (default: this machine)"))
    .opt(Opt::string("workspace").desc("Only this workspace"))
}

fn rows(value: Option<Value>) -> Vec<Value> {
    value
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// `readLayout`: no desktop app attached, or a host that predates `panes`, is no layout; any
/// other failure is reported, not hidden.
async fn read_layout(client: &Client, workspace_id: &str) -> Result<Value, String> {
    let input = json!({ "workspaceId": workspace_id });
    match client.query("panes.list", Some(&input), None).await {
        Ok(result) => Ok(result
            .and_then(|r| r.get("layout").cloned())
            .unwrap_or(Value::Null)),
        Err(error) => {
            let failure = Failure::Trpc(error);
            if target::code(&failure) == Some("PRECONDITION_FAILED")
                || target::no_procedure(&failure, "panes.")
            {
                return Ok(Value::Null);
            }
            Err(target::message(&failure))
        }
    }
}

pub async fn run(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host = scope.host_client(invocation).await?;
    let client = &host.client;
    let only = invocation.string("workspace");
    let terminal_input = only.map(|id| json!({ "workspaceId": id }));
    let (workspaces, terminals, agents) = tokio::join!(
        client.query("workspace.list", None, None),
        client.query("terminal.list", terminal_input.as_ref(), None),
        client.query("terminalAgents.list", None, None),
    );
    let mut workspaces = rows(workspaces?);
    let terminals = rows(terminals?.and_then(|t| t.get("sessions").cloned()));
    let agents = rows(agents?);
    if let Some(only) = only {
        workspaces.retain(|w| text(w, "id") == Some(only));
        if workspaces.is_empty() {
            return Err(CliError::new(
                format!("Workspace {only} is not on this host"),
                Some("List them with `organon workspaces list`, or pass --host"),
            )
            .into());
        }
    }
    let mut built = Vec::new();
    for workspace in &workspaces {
        let id = text(workspace, "id").unwrap_or_default();
        let layout = read_layout(client, id).await;
        built.push(build(workspace, &terminals, &agents, layout));
    }
    Ok(Outcome::Data {
        message: Some(format_snapshot(&built)),
        data: Some(json!({ "workspaces": built })),
    })
}

/// One workspace of `buildSnapshot`.
fn build(
    workspace: &Value,
    terminals: &[Value],
    agents: &[Value],
    layout: Result<Value, String>,
) -> Value {
    let terminals: Vec<Value> = terminals
        .iter()
        .filter(|t| t.get("workspaceId") == workspace.get("id"))
        .map(|t| {
            // A Map of the rows: the last row of a terminal wins.
            let agent = agents
                .iter()
                .rev()
                .find(|a| a.get("terminalId") == t.get("terminalId"));
            json!({
                "id": t.get("terminalId"),
                "title": t.get("title"),
                "agent": agent.map(|a| json!({
                    "id": a.get("agentId"),
                    "state": run_state(text(a, "lastEventType").unwrap_or_default()),
                })),
            })
        })
        .collect();
    let (layout, error) = match layout {
        Ok(layout) => (layout, Value::Null),
        Err(message) => (Value::Null, json!(message)),
    };
    json!({
        "id": workspace.get("id"),
        "name": workspace.get("name"),
        "project": field(workspace, "projectName"),
        "branch": field(workspace, "branch"),
        "terminals": terminals,
        "layout": layout,
        "layoutError": error,
    })
}

/// `formatSnapshot`.
fn format_snapshot(workspaces: &[Value]) -> String {
    if workspaces.is_empty() {
        return "No workspaces on this host.".into();
    }
    let string = |v: &Value| js_string(v);
    workspaces
        .iter()
        .map(|workspace| {
            let title: Vec<String> = [&workspace["project"], &workspace["name"]]
                .into_iter()
                .filter(|v| truthy(Some(v)))
                .map(string)
                .collect();
            let heading: Vec<String> = [
                Some(title.join(" / ")),
                truthy(Some(&workspace["branch"]))
                    .then(|| format!("[{}]", string(&workspace["branch"]))),
                Some(string(&workspace["id"])),
            ]
            .into_iter()
            .flatten()
            .filter(|p| !p.is_empty())
            .collect();
            let mut lines = vec![heading.join("  ")];
            let terminals = workspace["terminals"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if terminals.is_empty() {
                lines.push("  no live terminals".into());
            }
            for terminal in terminals {
                let parts: Vec<String> = [
                    Some(format!("  terminal {}", string(&terminal["id"]))),
                    truthy(Some(&terminal["title"]))
                        .then(|| format!("\"{}\"", string(&terminal["title"]))),
                    format_agent(terminal.get("agent")),
                ]
                .into_iter()
                .flatten()
                .collect();
                lines.push(parts.join("  "));
            }
            if truthy(Some(&workspace["layoutError"])) {
                lines.push(format!(
                    "  layout unavailable: {}",
                    string(&workspace["layoutError"])
                ));
            } else if truthy(Some(&workspace["layout"])) {
                lines.extend(
                    format_layout(&workspace["layout"])
                        .split('\n')
                        .map(|line| format!("  {line}")),
                );
            }
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_without_terminals_or_layout() {
        assert_eq!(format_snapshot(&[]), "No workspaces on this host.");
        let bare = build(
            &json!({ "id": "w", "name": "n" }),
            &[],
            &[],
            Err("boom".into()),
        );
        assert_eq!(bare["project"], Value::Null);
        assert_eq!(
            format_snapshot(&[bare]),
            "n  w\n  no live terminals\n  layout unavailable: boom"
        );
    }
}
