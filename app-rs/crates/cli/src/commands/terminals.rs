//! `organon terminals` (commands/terminals/); `attach` is in terminal_attach.rs.

use organon_host_client::CliError;
use regex::Regex;
use serde_json::{Value, json};

use super::agent_wait::{self, Abort, TerminalRef, WAIT_TARGETS};
use super::panes::interpolate;
use super::target;
use crate::output::{Outcome, js_number, js_string};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

/// `--workspace`, `--host` and `--local` of a command on one workspace.
pub fn workspace_options(cmd: Cmd) -> Cmd {
    cmd.opt(Opt::string("workspace").required().desc("Workspace ID"))
        .opt(Opt::string("host").desc("Host the workspace lives on (default: this machine)"))
        .opt(Opt::boolean("local").desc("The workspace is on this machine"))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        super::terminal_attach::spec(),
        workspace_options(Cmd::command(
            "close",
            "Close (dispose) a terminal running in a workspace",
        ))
        .opt(Opt::string("terminal").required().desc("Terminal ID to close")),
        workspace_options(Cmd::command(
            "create",
            "Create a terminal session in an existing workspace",
        ))
        .opt(Opt::string("command").desc(
            "Shell command to run in the terminal. Omit to open an interactive shell",
        ))
        .opt(Opt::string("cwd").desc("Working directory for the terminal (defaults to the worktree)")),
        workspace_options(Cmd::command(
            "list",
            "List the live terminal sessions in a workspace",
        )),
        workspace_options(Cmd::command(
            "read",
            "Read a terminal's current screen back as text",
        ))
        .opt(
            Opt::string("terminal")
                .required()
                .desc("Terminal ID to read"),
        )
        .opt(
            Opt::number("max-lines")
                .int()
                .desc("Cap returned rows from the bottom"),
        ),
        workspace_options(Cmd::command(
            "send",
            "Send a follow-up message or raw key presses to a terminal already running in a workspace",
        ))
        .opt(
            Opt::string("terminal")
                .required()
                .desc("Terminal ID (the sessionId `agents create` returned)"),
        )
        .opt(Opt::string("text").desc("Text to write into the terminal"))
        .opt(Opt::boolean("no-submit").desc("Stage the text without pressing Enter"))
        .opt(Opt::string("keys").desc(
            "Comma-separated key presses instead of text: a single character, esc, enter, tab, shift+tab, arrows, f1-f12, ctrl+<letter>, alt+<key>",
        ))
        .opt(Opt::boolean("wait").desc(
            "Block until the agent in the terminal reacts and reaches --until",
        ))
        .opt(until().desc(
            "With --wait: settled (finished its turn or needs input), idle, blocked, or working",
        ))
        .opt(timeout().desc("With --wait: seconds")),
        workspace_options(Cmd::command(
            "wait",
            "Block until a terminal's screen matches a pattern",
        ))
        .opt(Opt::string("terminal").required().desc("Terminal ID to watch"))
        .opt(
            Opt::string("match")
                .required()
                .desc("Regular expression to look for, e.g. 'listening on :\\d+'"),
        )
        .opt(
            Opt::number("max-lines")
                .int()
                .desc("Only search this many rows from the bottom"),
        )
        .opt(timeout().desc("Seconds before giving up")),
    ]
}

/// `--until` of the agent waits.
pub fn until() -> Opt {
    Opt::string("until")
        .one_of(WAIT_TARGETS)
        .default(json!("settled"))
}

/// `--timeout` of the waits, in seconds.
pub fn timeout() -> Opt {
    Opt::number("timeout").min(1.0).default(json!(600))
}

/// `${options.timeout}`.
pub fn timeout_text(invocation: &Invocation<'_>) -> String {
    js_string(&js_number(invocation.number("timeout").unwrap_or(600.0)))
}

fn option<'a>(invocation: &'a Invocation<'_>, name: &str) -> &'a str {
    invocation.string(name).unwrap_or_default()
}

pub async fn create(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = option(invocation, "workspace");
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let mut input = json!({ "workspaceId": workspace });
    if let Some(command) = invocation.string("command") {
        input["initialCommand"] = json!(command);
    }
    if let Some(cwd) = invocation.string("cwd") {
        input["cwd"] = json!(cwd);
    }
    let result = host
        .client
        .mutation("terminal.createSession", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let message = format!(
        "Created terminal {} in workspace {workspace}",
        interpolate(result.get("terminalId"))
    );
    Ok(Outcome::Data {
        data: Some(result),
        message: Some(message),
    })
}

pub async fn close(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = option(invocation, "workspace");
    let terminal = option(invocation, "terminal");
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let input = json!({ "terminalId": terminal, "workspaceId": workspace });
    let result = host
        .client
        .mutation("terminal.killSession", Some(&input), None)
        .await?;
    Ok(Outcome::Data {
        data: result,
        message: Some(format!("Closed terminal {terminal}")),
    })
}

pub async fn send(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let text = invocation.string("text");
    let keys = invocation.string("keys");
    if text.is_none() == keys.is_none() {
        return Err(CliError::new("Pass exactly one of --text or --keys", None).into());
    }
    let workspace = option(invocation, "workspace");
    let terminal_id = option(invocation, "terminal");
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let client = &host.client;
    let terminal = TerminalRef {
        workspace_id: workspace,
        terminal_id,
    };
    let wait = invocation.boolean("wait").unwrap_or(false);
    let before = if wait {
        agent_wait::observe(client, terminal).await?.binding
    } else {
        None
    };
    if wait && before.is_none() {
        return Err(CliError::new(
            format!("No agent is running in terminal {terminal_id}"),
            Some("--wait follows an agent's state; for a plain shell use `organon terminals wait --match`"),
        )
        .into());
    }

    let mut interrupted = false;
    let mut sent = match keys {
        Some(keys) => {
            let keys = agent_wait::parse_keys(keys)?;
            interrupted = keys.iter().any(|k| agent_wait::is_interrupt(k));
            for data in &keys {
                let mut input = terminal.input();
                input["data"] = json!(data);
                client
                    .mutation("terminal.writeInput", Some(&input), None)
                    .await?;
            }
            agent_wait::clear_after_interrupt(client, terminal, &keys).await?;
            json!({ "terminalId": terminal_id, "keys": keys.len() })
        }
        None => {
            let mut input = terminal.input();
            input["text"] = json!(text.unwrap_or_default());
            input["submit"] = json!(!invocation.boolean("no-submit").unwrap_or(false));
            client
                .mutation("terminal.send", Some(&input), None)
                .await?
                .unwrap_or(Value::Null)
        }
    };

    let Some(before) = before else {
        return Ok(Outcome::Data {
            data: Some(sent),
            message: Some(format!("Sent to terminal {terminal_id}")),
        });
    };
    // The interrupt clears the status without a new hook event, so the state it leaves is the
    // answer.
    let after = if interrupted {
        None
    } else {
        Some(
            before
                .get("lastEventAt")
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN),
        )
    };
    let waited = agent_wait::wait_for_agent(
        &mut Abort::new(),
        client,
        terminal,
        option(invocation, "until"),
        agent_wait::seconds(invocation.number("timeout").unwrap_or(600.0)),
        after,
    )
    .await?;
    let state = waited.observation.state();
    if waited.stalled {
        return Err(CliError::new(
            format!("The agent showed no activity within 10s of the send; it is {state}"),
            Some("The text may be sitting in its input box: check with `organon terminals read`"),
        )
        .into());
    }
    if state == "exited" {
        return Err(CliError::new(
            format!("The agent in terminal {terminal_id} is no longer running"),
            None,
        )
        .into());
    }
    if waited.timed_out {
        return Err(CliError::new(
            format!(
                "Timed out after {}s; agent is {state}",
                timeout_text(invocation)
            ),
            Some("Raise --timeout, or check it with `organon terminals read`"),
        )
        .into());
    }
    if let Some(map) = sent.as_object_mut() {
        map.insert("state".into(), json!(state));
    } else {
        sent = json!({ "state": state });
    }
    Ok(Outcome::Data {
        data: Some(sent),
        message: Some(format!("Sent to terminal {terminal_id}; agent is {state}")),
    })
}

pub async fn wait(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let source = option(invocation, "match");
    // shortcut: Rust's regex has no lookaround or backreferences, which JavaScript's has.
    let pattern = Regex::new(&format!("(?m){source}")).map_err(|error| {
        CliError::new(
            "--match is not a valid regular expression",
            Some(&error.to_string()),
        )
    })?;
    let workspace = option(invocation, "workspace");
    let terminal_id = option(invocation, "terminal");
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let client = &host.client;
    let mut snapshot_input = json!({ "terminalId": terminal_id, "workspaceId": workspace });
    if let Some(max) = invocation.number("max-lines") {
        snapshot_input["maxLines"] = js_number(max);
    }
    let list_input = json!({ "workspaceId": workspace });
    let find = |screen: &str| pattern.find(screen).map(|m| m.as_str().to_owned());
    let read = async || {
        let (snapshot, list) = tokio::try_join!(
            client.query("terminal.snapshot", Some(&snapshot_input), None),
            client.query("terminal.list", Some(&list_input), None),
        )?;
        let screen = snapshot.as_ref().and_then(|s| target::text(s, "text"));
        let alive = list
            .as_ref()
            .and_then(|l| l["sessions"].as_array())
            .is_some_and(|rows| {
                rows.iter()
                    .any(|s| target::text(s, "terminalId") == Some(terminal_id))
            });
        Ok::<_, Failure>((screen.and_then(find), alive))
    };
    let ((matched, alive), _) = agent_wait::poll_until(
        &mut Abort::new(),
        read,
        |(matched, alive): &(Option<String>, bool)| matched.is_some() || !alive,
        agent_wait::seconds(invocation.number("timeout").unwrap_or(600.0)),
        agent_wait::POLL_INTERVAL,
    )
    .await?;
    // The exit can be seen after the screen was read, so read it once more for output printed
    // just before the terminal ended.
    let matched = match matched {
        Some(matched) => Some(matched),
        None if !alive => client
            .query("terminal.snapshot", Some(&snapshot_input), None)
            .await
            .ok()
            .flatten()
            .and_then(|s| target::text(&s, "text").and_then(find)),
        None => None,
    };
    if let Some(matched) = matched {
        return Ok(Outcome::Data {
            data: Some(json!({ "terminalId": terminal_id, "matched": matched })),
            message: Some(matched),
        });
    }
    if !alive {
        return Err(CliError::new(
            format!("Terminal {terminal_id} exited without a match for {source}"),
            Some("Read its last screen with `organon terminals read`"),
        )
        .into());
    }
    Err(CliError::new(
        format!(
            "Timed out after {}s without a match for {source}",
            timeout_text(invocation)
        ),
        Some("Check the screen with `organon terminals read`"),
    )
    .into())
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = invocation.string("workspace").unwrap_or_default();
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let input = json!({ "workspaceId": workspace });
    let result = host
        .client
        .query("terminal.list", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let count = result["sessions"].as_array().map_or(0, Vec::len);
    Ok(Outcome::Data {
        data: Some(result),
        message: Some(format!("{count} terminal(s) in workspace {workspace}")),
    })
}

pub async fn read(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let workspace = invocation.string("workspace").unwrap_or_default();
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let mut input = json!({
        "terminalId": invocation.string("terminal"),
        "workspaceId": workspace,
    });
    if let Some(max) = invocation.number("max-lines") {
        input["maxLines"] = crate::output::js_number(max);
    }
    let result = host
        .client
        .query("terminal.snapshot", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let text = target::text(&result, "text").map(str::to_owned);
    Ok(Outcome::Data {
        data: Some(result),
        message: text,
    })
}
