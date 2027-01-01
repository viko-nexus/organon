//! `organon terminals list` and `read` (commands/terminals/).

use serde_json::{Value, json};

use super::target;
use crate::output::Outcome;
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
    ]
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
