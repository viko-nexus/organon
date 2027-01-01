//! The pane layout operations of `organon panes` (commands/panes/*, shared.ts).

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use serde_json::{Map, Value, json};

use super::panes::{call_panes, format_layout, interpolate};
use super::target::{self, text};
use crate::output::{Outcome, js_number, js_string, truthy};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

/// `PANE_SPLIT_DIRECTIONS`.
const DIRECTIONS: &[&str] = &["right", "left", "down", "up"];
/// `SIDEBAR_TOOLS`.
const SIDEBAR_TOOLS: &[&str] = &["changes", "file", "files", "browser"];

/// `workspaceOptions` of commands/panes/shared.ts.
fn pane_cmd(name: &'static str, description: &'static str) -> Cmd {
    Cmd::command(name, description)
        .opt(Opt::string("workspace").required().desc("Workspace ID"))
        .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)"))
}

fn direction() -> Opt {
    Opt::string("direction")
        .one_of(DIRECTIONS)
        .desc("Side to place the pane on: right, left, down, or up")
}

/// `terminalOptions`.
fn with_terminal(cmd: Cmd) -> Cmd {
    cmd.opt(Opt::string("terminal").desc("Existing terminal session to show in the new pane"))
        .opt(Opt::string("command").desc("Command to run in the new terminal"))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        pane_cmd(
            "close",
            "Close a pane and end its terminal, or keep the terminal running in the background",
        )
        .opt(Opt::string("pane").required().desc("Pane ID"))
        .opt(
            Opt::boolean("keep-terminal")
                .desc("Keep the terminal running in the background instead of ending it"),
        ),
        pane_cmd(
            "equalize",
            "Give the panes in a tab equal space (every tab by default)",
        )
        .opt(Opt::string("tab").desc("Only equalize this tab")),
        pane_cmd("focus", "Make a pane and its tab the active ones")
            .opt(Opt::string("pane").required().desc("Pane ID")),
        pane_cmd(
            "move",
            "Move a pane next to another pane (--to and --direction), into a new tab (--new-tab), or into a new tab in the right sidebar or main area (--sidebar, --main)",
        )
        .opt(Opt::string("pane").required().desc("Pane to move"))
        .opt(Opt::string("to").desc("Pane to place it next to"))
        .opt(direction())
        .opt(Opt::boolean("new-tab").desc("Move the pane into a new tab of its own"))
        .opt(Opt::boolean("sidebar").desc("Move the pane into a new tab in the right sidebar"))
        .opt(Opt::boolean("main").desc("Move the pane into a new tab in the main area")),
        with_terminal(pane_cmd(
            "new-tab",
            "Open a new tab with a terminal or chat pane, in the main area or the right sidebar. Creates a terminal unless --terminal or --session is set",
        ))
        .opt(Opt::string("session").desc("Chat session to show in the new tab"))
        .opt(Opt::boolean("focus").desc("Select the new tab"))
        .opt(Opt::boolean("sidebar").desc("Open the tab in the right sidebar")),
        pane_cmd(
            "open",
            "Open Changes, a file, Files, or a browser in the right sidebar and show it. Reuses its tab if one is open",
        )
        .arg(
            Arg::positional("what", "changes, file, files, or browser")
                .required()
                .one_of(SIDEBAR_TOOLS),
        )
        .arg(Arg::positional(
            "path",
            "File to show: in the editor for `file`, or its diff for `changes`",
        ))
        .opt(Opt::string("url").desc("Address to open in the browser"))
        .opt(
            Opt::number("line")
                .int()
                .min(1.0)
                .desc("Line to scroll to in the file"),
        )
        .opt(
            Opt::boolean("background")
                .desc("Add the tab without showing the sidebar or changing its active tab"),
        ),
        pane_cmd(
            "resize",
            "Resize a pane to a share of the split that holds it (0.3 = 30%)",
        )
        .opt(Opt::string("pane").required().desc("Pane to resize"))
        .opt(
            Opt::number("ratio")
                .required()
                .range(0.05, 0.95)
                .desc("Share of the parent split to give the pane, 0.05 to 0.95"),
        ),
        Cmd::group(
            "sidebar",
            "Show or hide the right sidebar of a workspace",
            vec![
                pane_cmd(
                    "show",
                    "Show the right sidebar. Without --full-screen, a full-screen sidebar goes back to its width",
                )
                .opt(Opt::boolean("full-screen").desc("Expand the sidebar to fill the workspace")),
                pane_cmd("hide", "Hide the right sidebar. Its tabs stay open"),
            ],
        ),
        with_terminal(
            pane_cmd(
                "split",
                "Split a pane and show a terminal in the new pane. Creates a terminal unless --terminal is set",
            )
            .opt(Opt::string("pane").required().desc("Pane to split"))
            .opt(direction().required()),
        ),
        pane_cmd(
            "swap",
            "Swap the places of two panes, in the same tab or across tabs",
        )
        .opt(Opt::string("pane").required().desc("First pane"))
        .opt(Opt::string("with").required().desc("Second pane")),
    ]
}

/// A panes call on the host `--host` names, else this machine.
struct Panes {
    client: Client,
    workspace: String,
}

impl Panes {
    /// After the middleware's login (`ctx`) and the command's own checks, as the TS order is.
    async fn new(
        ctx: crate::context::Context,
        invocation: &Invocation<'_>,
        env: &Env,
    ) -> Result<Self, Failure> {
        let scope = target::scope(env, ctx)?;
        let host = scope.host_client(invocation).await?;
        Ok(Self {
            client: host.client,
            workspace: invocation
                .string("workspace")
                .unwrap_or_default()
                .to_owned(),
        })
    }

    /// `client.panes.<op>.mutate({ workspaceId, ...fields })` inside `callPanes`.
    async fn call(&self, op: &str, fields: Value) -> Result<Value, Failure> {
        let mut input = Map::new();
        input.insert("workspaceId".into(), json!(self.workspace));
        input.extend(fields.as_object().cloned().unwrap_or_default());
        Ok(self
            .client
            .mutation(&format!("panes.{op}"), Some(&Value::Object(input)), None)
            .await
            .map_err(|e| call_panes(e.into()))?
            .unwrap_or(Value::Null))
    }

    /// `withPaneTerminal`: `place` with `--terminal`, or with a terminal made for it that is
    /// killed again if placing fails, so no orphan session is left.
    async fn with_terminal(
        &self,
        invocation: &Invocation<'_>,
        op: &str,
        fields: Value,
    ) -> Result<Value, Failure> {
        let given = invocation.string("terminal").filter(|t| !t.is_empty());
        let command = invocation.string("command").filter(|c| !c.is_empty());
        if given.is_some() && command.is_some() {
            return Err(CliError::new(
                "--command only applies to a new terminal",
                Some("Drop --terminal to create one, or drop --command"),
            )
            .into());
        }
        let terminal = match invocation.string("terminal") {
            Some(terminal) => terminal.to_owned(),
            None => {
                let mut input = json!({ "workspaceId": self.workspace });
                if let Some(command) = invocation.string("command") {
                    input["initialCommand"] = json!(command);
                }
                let created = self
                    .client
                    .mutation("terminal.createSession", Some(&input), None)
                    .await?
                    .unwrap_or(Value::Null);
                text(&created, "terminalId").unwrap_or_default().to_owned()
            }
        };
        let mut fields = fields;
        fields["terminalId"] = json!(terminal);
        match self.call(op, fields).await {
            Ok(mut result) => {
                if let Some(map) = result.as_object_mut() {
                    map.insert("terminalId".into(), json!(terminal));
                }
                Ok(result)
            }
            // A timeout is not a rejection: the desktop may still place the pane, so killing
            // the terminal would leave that pane on a dead session.
            Err(failure) if target::code(&failure) == Some("TIMEOUT") => Err(CliError::new(
                format!("The desktop app did not confirm in time; terminal {terminal} is kept"),
                Some("Check with `organon panes list`; close it with `organon terminals close` if no pane shows it"),
            )
            .into()),
            Err(failure) => {
                if invocation.string("terminal").is_none() {
                    let input = json!({ "workspaceId": self.workspace, "terminalId": terminal });
                    let _ = self
                        .client
                        .mutation("terminal.killSession", Some(&input), None)
                        .await;
                }
                Err(failure)
            }
        }
    }
}

/// `layoutResult`.
fn layout_result(summary: String, result: Value) -> Outcome {
    let layout = format_layout(&result["layout"]);
    Outcome::Data {
        data: Some(result),
        message: Some(format!("{summary}\n{layout}")),
    }
}

/// `requireSidebar`: a desktop app older than the sidebar ops reports no sidebar.
fn require_sidebar(layout: &Value, done: &str) -> Result<(), Failure> {
    if truthy(layout.get("sidebar")) {
        return Ok(());
    }
    Err(CliError::new(
        format!("The desktop app on this host has no sidebar support; {done}"),
        Some("Update the Organon desktop app on that host"),
    )
    .into())
}

fn show(result: &Value, key: &str) -> String {
    interpolate(result.get(key))
}

pub async fn run(
    path: &[&str],
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let option = |name: &str| invocation.string(name).unwrap_or_default().to_owned();
    let flag = |name: &str| invocation.boolean(name).unwrap_or(false);
    let ctx = target::context(env, invocation).await?;
    // `move` and `open` check their flags before they resolve the host.
    if path == ["move"] {
        return move_pane(ctx, invocation, env).await;
    }
    if path == ["open"] {
        return open(ctx, invocation, env).await;
    }
    let panes = Panes::new(ctx, invocation, env).await?;
    match path {
        ["close"] => {
            let keep = flag("keep-terminal");
            let result = panes
                .call(
                    "close",
                    json!({ "paneId": option("pane"), "keepTerminal": keep }),
                )
                .await?;
            let ended = if truthy(result.get("terminalId")) && !keep {
                format!("; ended terminal {}", show(&result, "terminalId"))
            } else {
                String::new()
            };
            Ok(layout_result(
                format!("Closed {}{ended}", option("pane")),
                result,
            ))
        }
        ["equalize"] => {
            let tab = invocation.string("tab");
            let result = panes
                .call("equalize", tab.map_or(json!({}), |t| json!({ "tabId": t })))
                .await?;
            let summary = match tab.filter(|t| !t.is_empty()) {
                Some(tab) => format!("Equalized tab {tab}"),
                None => "Equalized every tab".into(),
            };
            Ok(layout_result(summary, result))
        }
        ["focus"] => {
            let result = panes
                .call("focus", json!({ "paneId": option("pane") }))
                .await?;
            Ok(layout_result(format!("Focused {}", option("pane")), result))
        }
        ["new-tab"] => new_tab(&panes, invocation).await,
        ["resize"] => {
            let ratio = invocation.number("ratio").unwrap_or_default();
            let result = panes
                .call(
                    "resize",
                    json!({ "paneId": option("pane"), "ratio": js_number(ratio) }),
                )
                .await?;
            let percent = js_string(&js_number((ratio * 100.0 + 0.5).floor()));
            Ok(layout_result(
                format!("Resized {} to {percent}%", option("pane")),
                result,
            ))
        }
        ["sidebar", "show"] => {
            let full = flag("full-screen");
            let result = panes
                .call("sidebar", json!({ "open": true, "fullScreen": full }))
                .await?;
            let summary = if full {
                "Sidebar shown full screen"
            } else {
                "Sidebar shown"
            };
            Ok(layout_result(summary.into(), result))
        }
        ["sidebar", "hide"] => {
            let result = panes.call("sidebar", json!({ "open": false })).await?;
            Ok(layout_result("Sidebar hidden".into(), result))
        }
        ["split"] => {
            let direction = option("direction");
            let result = panes
                .with_terminal(
                    invocation,
                    "split",
                    json!({ "paneId": option("pane"), "direction": direction }),
                )
                .await?;
            Ok(layout_result(
                format!(
                    "Split {} {direction}: pane {}, terminal {}",
                    option("pane"),
                    show(&result, "paneId"),
                    show(&result, "terminalId")
                ),
                result,
            ))
        }
        ["swap"] => {
            let result = panes
                .call(
                    "swap",
                    json!({ "paneId": option("pane"), "withPaneId": option("with") }),
                )
                .await?;
            Ok(layout_result(
                format!("Swapped {} and {}", option("pane"), option("with")),
                result,
            ))
        }
        _ => Err(CliError::new(format!("Not ported yet: panes {}", path.join(" ")), None).into()),
    }
}

async fn new_tab(panes: &Panes, invocation: &Invocation<'_>) -> Result<Outcome, Failure> {
    let sidebar = invocation.boolean("sidebar").unwrap_or(false);
    let mut fields = json!({});
    if sidebar {
        fields["area"] = json!("sidebar");
    }
    if invocation.boolean("focus").unwrap_or(false) {
        fields["focus"] = json!(true);
    }
    let after = |result: &Value| {
        if sidebar {
            require_sidebar(
                &result["layout"],
                &format!(
                    "tab {} opened in the main area instead",
                    show(result, "tabId")
                ),
            )?;
        }
        Ok::<_, Failure>(())
    };
    if let Some(session) = invocation.string("session").filter(|s| !s.is_empty()) {
        let terminal = invocation.string("terminal").filter(|t| !t.is_empty());
        if terminal.is_some() || invocation.string("command").is_some_and(|c| !c.is_empty()) {
            return Err(CliError::new(
                "--session opens a chat, not a terminal",
                Some("Drop --terminal and --command, or drop --session"),
            )
            .into());
        }
        let mut input = json!({ "sessionId": session });
        input
            .as_object_mut()
            .into_iter()
            .for_each(|m| m.extend(fields.as_object().cloned().unwrap_or_default()));
        let result = panes.call("newTab", input).await.map_err(|failure| {
            // An older host drops `sessionId` and then asks for a terminal.
            if target::message(&failure).contains("terminalId") {
                return CliError::new(
                    "This host is too old to open a chat session in a tab",
                    Some("Update the Organon desktop app on that host"),
                )
                .into();
            }
            failure
        })?;
        after(&result)?;
        let summary = format!(
            "New tab {}: pane {}, chat session {session}",
            show(&result, "tabId"),
            show(&result, "paneId")
        );
        return Ok(layout_result(summary, result));
    }
    let result = panes.with_terminal(invocation, "newTab", fields).await?;
    after(&result)?;
    let summary = format!(
        "New tab {}: pane {}, terminal {}",
        show(&result, "tabId"),
        show(&result, "paneId"),
        show(&result, "terminalId")
    );
    Ok(layout_result(summary, result))
}

/// `panes move`.
async fn move_pane(
    ctx: crate::context::Context,
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let flag = |name: &str| invocation.boolean(name).unwrap_or(false);
    let pane = invocation.string("pane").unwrap_or_default();
    let to = invocation.string("to").filter(|t| !t.is_empty());
    let direction = invocation.string("direction").filter(|d| !d.is_empty());
    let targets = ["new-tab", "sidebar", "main"]
        .iter()
        .filter(|f| flag(f))
        .count();
    if targets > 1 {
        return Err(
            CliError::new("Pass only one of --new-tab, --sidebar, and --main", None).into(),
        );
    }
    if targets == 1 {
        if to.is_some() || direction.is_some() {
            return Err(CliError::new(
                "--new-tab, --sidebar, and --main cannot be used with --to or --direction",
                None,
            )
            .into());
        }
        let area = if flag("sidebar") {
            Some("sidebar")
        } else if flag("main") {
            Some("main")
        } else {
            None
        };
        let panes = Panes::new(ctx, invocation, env).await?;
        let mut fields = json!({ "paneId": pane });
        if let Some(area) = area {
            fields["area"] = json!(area);
        }
        let result = panes.call("moveToNewTab", fields).await?;
        if area == Some("sidebar") {
            require_sidebar(
                &result["layout"],
                &format!(
                    "{pane} moved to new tab {} in its own area",
                    show(&result, "tabId")
                ),
            )?;
        }
        let place = if area == Some("sidebar") {
            " in the sidebar"
        } else {
            ""
        };
        let summary = format!("Moved {pane} to new tab {}{place}", show(&result, "tabId"));
        return Ok(layout_result(summary, result));
    }
    let (Some(to), Some(direction)) = (to, direction) else {
        return Err(CliError::new(
            "Say where to move the pane",
            Some(
                "Pass --to PANE --direction right|left|down|up, or --new-tab, --sidebar, or --main",
            ),
        )
        .into());
    };
    let panes = Panes::new(ctx, invocation, env).await?;
    let result = panes
        .call(
            "move",
            json!({ "paneId": pane, "targetPaneId": to, "direction": direction }),
        )
        .await?;
    let placement = match direction {
        "right" => "right of",
        "left" => "left of",
        "down" => "below",
        _ => "above",
    };
    Ok(layout_result(
        format!("Moved {pane} {placement} {to}"),
        result,
    ))
}

/// `panes open`.
async fn open(
    ctx: crate::context::Context,
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let tool = invocation.arg("what").unwrap_or_default();
    let path = invocation.arg("path").filter(|p| !p.is_empty());
    let url = invocation.string("url");
    let line = invocation.number("line");
    if tool == "file" && path.is_none() {
        return Err(CliError::new(
            "Say which file to open",
            Some("organon panes open file src/app.ts"),
        )
        .into());
    }
    if path.is_some() && tool != "file" && tool != "changes" {
        return Err(CliError::new(
            "A path only applies to `open file` and `open changes`",
            None,
        )
        .into());
    }
    if line.is_some_and(|l| l != 0.0) && path.is_none() {
        return Err(CliError::new("--line needs a file path", None).into());
    }
    if url.is_some_and(|u| !u.is_empty()) && tool != "browser" {
        return Err(CliError::new("--url only applies to `open browser`", None).into());
    }
    let panes = Panes::new(ctx, invocation, env).await?;
    let mut fields = json!({ "tool": tool });
    if let Some(url) = url {
        fields["url"] = json!(url);
    }
    if let Some(path) = invocation.arg("path") {
        fields["path"] = json!(path);
    }
    if let Some(line) = line {
        fields["line"] = js_number(line);
    }
    if invocation.boolean("background").unwrap_or(false) {
        fields["background"] = json!(true);
    }
    let result = panes.call("open", fields).await?;
    let shown = path.map(|p| format!(" {p}")).unwrap_or_default();
    let summary = format!(
        "Sidebar {tool}{shown}: pane {} in tab {}",
        show(&result, "paneId"),
        show(&result, "tabId")
    );
    Ok(layout_result(summary, result))
}
