//! `organon notifications show` (commands/notifications/show).

use organon_host_client::CliError;
use serde_json::{Value, json};

use super::target;
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command(
            "show",
            "Show a desktop notification; clicking it opens the terminal that sent it",
        )
        .arg(Arg::positional("title", "Notification title").required())
        .opt(Opt::string("body").desc("Text under the title"))
        .opt(Opt::boolean("sound").desc("Play the notification sound set in the app"))
        .opt(
            Opt::string("workspace")
                .desc("Workspace to open on click (default: the calling terminal's)"),
        )
        .opt(
            Opt::string("terminal")
                .desc("Terminal to open on click (default: the calling terminal)"),
        )
        .opt(Opt::string("host").desc("Host whose desktop app shows it (default: this machine)")),
    ]
}

/// `clickTarget`: inside an Organon terminal, a click on the notification opens that terminal.
fn click_target(invocation: &Invocation<'_>, env: &Env) -> Option<Value> {
    let from_env = !invocation.string("host").is_some_and(|h| !h.is_empty());
    let pick = |option: &str, var: &str| {
        invocation
            .string(option)
            .or_else(|| from_env.then(|| env.get(var)).flatten())
            .filter(|v| !v.is_empty())
    };
    let workspace = pick("workspace", "ORGANON_WORKSPACE_ID")?;
    let terminal = pick("terminal", "ORGANON_TERMINAL_ID")?;
    Some(json!({ "workspaceId": workspace, "terminalId": terminal }))
}

pub async fn show(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host = scope.host_client(invocation).await?;
    let click = click_target(invocation, env);
    let mut input = json!({
        "title": invocation.args.get("title"),
        "sound": invocation.boolean("sound").unwrap_or(false),
    });
    if let Some(body) = invocation.string("body") {
        input["body"] = json!(body);
    }
    if let Some(click) = &click {
        input["target"] = click.clone();
    }
    let result = host
        .client
        .mutation("notifications.show", Some(&input), None)
        .await
        .map_err(|error| {
            let failure = Failure::Trpc(error);
            if target::no_procedure(&failure, "notifications.show") {
                return CliError::new(
                    "This host is too old for `organon notifications show`",
                    Some("Update the Organon desktop app on that host"),
                )
                .into();
            }
            failure
        })?
        .unwrap_or(Value::Null);
    if !crate::output::truthy(result.get("shown")) {
        return Err(CliError::new(
            "The desktop app could not show a notification",
            Some(
                "Notifications are not supported or are turned off for Organon in system settings",
            ),
        )
        .into());
    }
    let mut data = result;
    data["target"] = click.unwrap_or(Value::Null);
    Ok(Outcome::Data {
        data: Some(data),
        message: Some("Notification shown".into()),
    })
}
