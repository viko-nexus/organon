//! `organon panes list` (commands/panes/) and the layout text of `lib/pane-layout-format.ts`.

use organon_host_client::CliError;
use serde_json::{Value, json};

use super::target::{self, field};
use crate::output::{Outcome, js_string, truthy};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    let mut specs = vec![
        Cmd::command(
            "list",
            "List the tabs of a workspace, in the main area and the right sidebar, and the split tree of panes in each tab",
        )
        .opt(Opt::string("workspace").required().desc("Workspace ID"))
        .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)")),
    ];
    specs.extend(super::pane_ops::specs());
    specs
}

/// `callPanes`: a host without the `panes` router is told to update.
pub(super) fn call_panes(failure: Failure) -> Failure {
    if target::no_procedure(&failure, "panes.") {
        return CliError::new(
            "This host is too old for `organon panes`",
            Some("Update the Organon desktop app on that host"),
        )
        .into();
    }
    failure
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host = scope.host_client(invocation).await?;
    let input = json!({ "workspaceId": invocation.string("workspace") });
    let result = host
        .client
        .query("panes.list", Some(&input), None)
        .await
        .map_err(|e| call_panes(e.into()))?
        .unwrap_or(Value::Null);
    let layout = result.get("layout").cloned().unwrap_or(Value::Null);
    Ok(Outcome::Data {
        message: Some(format_layout(&layout)),
        data: Some(layout),
    })
}

/// A template literal's `${value}`.
pub(super) fn interpolate(value: Option<&Value>) -> String {
    value.map_or_else(|| "undefined".into(), js_string)
}

/// `formatAgent`.
pub fn format_agent(agent: Option<&Value>) -> Option<String> {
    truthy(agent).then(|| {
        let agent = agent.unwrap_or(&Value::Null);
        format!(
            "{} · {}",
            interpolate(agent.get("id")),
            interpolate(agent.get("state"))
        )
    })
}

fn describe_pane(pane: &Value) -> String {
    let title = field(pane, "terminalTitle").or_else(|| pane.get("title"));
    [
        Some(interpolate(pane.get("id"))),
        Some(interpolate(pane.get("kind"))),
        truthy(title).then(|| format!("\"{}\"", interpolate(title))),
        format_agent(pane.get("agent")),
        truthy(pane.get("terminalId"))
            .then(|| format!("terminal {}", interpolate(pane.get("terminalId")))),
        truthy(pane.get("active")).then(|| "(active)".to_owned()),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("  ")
}

fn format_node(node: &Value, tab: &Value, depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    if node.get("type").and_then(Value::as_str) == Some("split") {
        // Math.round
        let first = (node["ratio"].as_f64().unwrap_or(f64::NAN) * 100.0 + 0.5).floor();
        let (first, second) = if first.is_nan() {
            ("NaN".to_owned(), "NaN".to_owned())
        } else {
            (
                js_string(&crate::output::js_number(first)),
                js_string(&crate::output::js_number(100.0 - first)),
            )
        };
        lines.push(format!(
            "{indent}{} {first}/{second}",
            interpolate(node.get("direction"))
        ));
        format_node(&node["first"], tab, depth + 1, lines);
        format_node(&node["second"], tab, depth + 1, lines);
        return;
    }
    let pane = tab["panes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p.get("id") == node.get("paneId"));
    lines.push(format!(
        "{indent}{}",
        pane.map_or_else(|| interpolate(node.get("paneId")), describe_pane)
    ));
}

fn format_tabs(tabs: &[Value], lines: &mut Vec<String>) {
    for tab in tabs {
        let title = field(tab, "title").map_or_else(String::new, js_string);
        let active = if truthy(tab.get("active")) {
            "(active)"
        } else {
            ""
        };
        let head = [
            format!("tab {}", interpolate(tab.get("id"))),
            title,
            active.into(),
        ];
        lines.push(
            head.into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\t"),
        );
        format_node(&tab["layout"], tab, 1, lines);
    }
}

fn tabs(value: &Value) -> &[Value] {
    value["tabs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// `formatLayout`.
pub fn format_layout(layout: &Value) -> String {
    let mut lines = Vec::new();
    let Some(sidebar) = layout.get("sidebar").filter(|s| truthy(Some(s))) else {
        if tabs(layout).is_empty() {
            return "No panes open in this workspace.".into();
        }
        format_tabs(tabs(layout), &mut lines);
        return lines.join("\n");
    };
    lines.push("Main".into());
    if tabs(layout).is_empty() {
        lines.push("No tabs.".into());
    }
    format_tabs(tabs(layout), &mut lines);
    let state = if !truthy(sidebar.get("open")) {
        "hidden"
    } else if truthy(sidebar.get("fullScreen")) {
        "shown, full screen"
    } else {
        "shown"
    };
    lines.push(String::new());
    lines.push(format!("Sidebar ({state})"));
    if tabs(sidebar).is_empty() {
        lines.push("No tabs.".into());
    }
    format_tabs(tabs(sidebar), &mut lines);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_with_a_sidebar_and_without_tabs() {
        assert_eq!(
            format_layout(&json!({ "tabs": [] })),
            "No panes open in this workspace."
        );
        let layout = json!({
            "tabs": [],
            "sidebar": { "open": true, "fullScreen": true, "tabs": [{
                "id": "s1", "title": "Changes", "active": false,
                "layout": { "type": "pane", "paneId": "gone" }, "panes": [],
            }] },
        });
        assert_eq!(
            format_layout(&layout),
            "Main\nNo tabs.\n\nSidebar (shown, full screen)\ntab s1\tChanges\n  gone"
        );
        let split = json!({ "tabs": [{ "id": "t", "active": true, "panes": [], "layout": {
            "type": "split", "direction": "column", "ratio": 0.333,
            "first": { "type": "pane", "paneId": "a" }, "second": { "type": "pane", "paneId": "b" },
        } }] });
        assert_eq!(
            format_layout(&split),
            "tab t\t(active)\n  column 33/67\n    a\n    b"
        );
    }
}
