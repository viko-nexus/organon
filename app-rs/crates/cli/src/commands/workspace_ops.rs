//! `organon workspaces create`, `update`, `archive` and `open` (commands/workspaces/).

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use serde_json::{Map, Value, json};

use super::panes::interpolate;
use super::target;
use super::workspaces::links;
use crate::output::{Outcome, truthy};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

fn host_options(cmd: Cmd, host: &'static str, local: &'static str) -> Cmd {
    cmd.opt(Opt::string("host").desc(host))
        .opt(Opt::boolean("local").desc(local))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        host_options(
            Cmd::command(
                "archive",
                "Archive workspaces by ID, on this machine or the host --host names. A worktree's folder is removed with any uncommitted changes; its branch stays, so a restore brings back only committed work",
            )
            .alias("delete")
            .arg(Arg::positional("ids", "Workspace IDs").required().variadic()),
            "Host the workspaces live on",
            "The workspaces are on this machine",
        ),
        host_options(
            Cmd::command(
                "create",
                "Create a workspace on this machine, or on the host --host names",
            ),
            "Create on this host (machineId)",
            "Create on this machine",
        )
        .opt(Opt::string("project").desc("Project ID. Required unless --session"))
        .opt(Opt::boolean("session").desc(
            "Create a project-less session (a managed scratch folder). Cannot be combined with --project",
        ))
        .opt(Opt::string("name").desc("Workspace name"))
        .opt(Opt::string("checkout").desc(
            "Where the files live: `worktree` (default) checks out --branch in its own worktree; `local` uses the project's checkout as it is — no branch switch, files shared with the project's other local workspaces",
        ))
        .opt(Opt::string("branch").desc(
            "Git branch the workspace works on (required unless --pr, --task, or --checkout local is set)",
        ))
        .opt(Opt::number("pr").desc("PR number — checks out the verified PR head"))
        .opt(Opt::string("task").desc(
            "Task ID to link. When --branch is omitted, the task's provider branch name (e.g. Linear's) is used verbatim",
        ))
        .opt(Opt::string("base-branch").desc(
            "Branch to start from when --branch does not exist (defaults to the project default)",
        ))
        .opt(Opt::boolean("skip-branch-prefix").desc(
            "Use --branch exactly as given instead of namespacing it under the project branch prefix",
        ))
        .opt(Opt::string("agent").desc(
            "Agent to spawn after creation. Preset id (`claude`, `codex`, …), HostAgentConfig instance UUID, or `organon`",
        ))
        .opt(Opt::string("prompt").desc(
            "Initial prompt the agent starts with. Required when --agent is set",
        ))
        .opt(Opt::string("model").desc(
            "Model for the spawned agent (agent-specific; omit to use the agent default)",
        ))
        .opt(Opt::string("effort").desc(
            "Reasoning effort for the spawned agent (agent-specific; omit to use the agent default)",
        ))
        .opt(Opt::string("command").desc(
            "Shell command to run in the new workspace after creation",
        ))
        .opt(Opt::string("attachment").variadic().desc(
            "Local file path to give the agent as an attachment. Repeatable. Only used when --agent is set",
        ))
        .opt(Opt::string("tag").variadic().desc(
            "Workspace tag. Repeatable. Each tag files the workspace into a sidebar folder of the same name",
        )),
        host_options(
            Cmd::command("open", "Open a workspace in the Organon desktop app")
                .arg(Arg::positional("id", "Workspace ID").required()),
            "Host the workspace lives on (default: this machine)",
            "The workspace is on this machine",
        )
        .opt(Opt::boolean("print").desc(
            "Print the deep link URL instead of opening the desktop app",
        )),
        host_options(
            Cmd::command(
                "update",
                "Update a workspace on this machine, or on the host --host names",
            )
            .arg(Arg::positional("id", "Workspace UUID").required()),
            "Host the workspace lives on (default: this machine)",
            "The workspace is on this machine",
        )
        .opt(Opt::string("name").desc("Workspace name"))
        .opt(Opt::string("task-id").desc("Link the workspace to a task by id"))
        .opt(Opt::boolean("clear-task").desc("Unlink the workspace from its task"))
        .opt(Opt::string("tag").variadic().desc(
            "Replace the workspace's tag set. Repeatable. Each tag files the workspace into a sidebar folder of the same name",
        ))
        .opt(Opt::boolean("clear-tags").desc("Remove every tag from the workspace")),
    ]
}

fn fail(message: impl Into<String>, hint: Option<&str>) -> Failure {
    CliError::new(message, hint).into()
}

/// `{ ...result, url, webUrl }` of a created workspace.
fn with_links(env: &Env, result: &Value) -> (Value, String) {
    let (url, web_url) = links(env, &interpolate(result["workspace"].get("id")));
    let mut data = result.as_object().cloned().unwrap_or_default();
    data.insert("url".into(), json!(url));
    data.insert("webUrl".into(), json!(web_url));
    (Value::Object(data), web_url)
}

pub async fn create(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host_id = scope.workspace_host(invocation)?;
    let string = |name: &str| invocation.string(name);
    let given = |name: &str| string(name).filter(|v| !v.is_empty());
    let flag = |name: &str| invocation.boolean(name).unwrap_or(false);
    let pr = invocation.number("pr");
    let tags = invocation.strings("tag").filter(|t| !t.is_empty());

    let project = string("project");
    let session = flag("session");
    if session && project.is_some() {
        return Err(fail("--session cannot be combined with --project", None));
    }
    if project.is_none() && !session {
        return Err(fail(
            "Specify --project or --session",
            Some(
                "Use --project <id> for a project workspace or --session for a project-less scratch folder",
            ),
        ));
    }
    let is_session = project.is_none();
    let checkout = string("checkout").unwrap_or("worktree");
    if checkout != "worktree" && checkout != "local" {
        return Err(fail(
            format!("Unknown checkout \"{checkout}\""),
            Some("Use --checkout worktree or --checkout local"),
        ));
    }
    if is_session && string("checkout").is_some() {
        return Err(fail(
            "--checkout requires --project",
            Some("Sessions are project-less scratch folders with no checkout to share"),
        ));
    }
    let branch_flags = [
        ("--branch", string("branch").is_some()),
        ("--pr", pr.is_some()),
        ("--base-branch", string("base-branch").is_some()),
    ];
    if is_session {
        for (name, set) in branch_flags.into_iter().chain([
            ("--task", string("task").is_some()),
            ("--skip-branch-prefix", flag("skip-branch-prefix")),
            ("--tag", tags.is_some()),
        ]) {
            if set {
                return Err(fail(
                    format!("{name} requires --project"),
                    Some("Sessions are project-less scratch folders with no git branch semantics"),
                ));
            }
        }
    } else if checkout == "local" {
        for (name, set) in branch_flags
            .into_iter()
            .chain([("--skip-branch-prefix", flag("skip-branch-prefix"))])
        {
            if set {
                return Err(fail(
                    format!("{name} cannot be combined with --checkout local"),
                    Some(
                        "A local workspace uses the project's checkout as it is; pick --checkout worktree to check out a branch",
                    ),
                ));
            }
        }
    } else {
        let pr_set = pr.is_some_and(|n| n != 0.0 && !n.is_nan());
        if given("branch").is_some() && pr_set {
            return Err(fail(
                "Specify only one of --branch or --pr",
                Some("Use --branch <name> or --pr <number>"),
            ));
        }
        if given("branch").is_none() && !pr_set && given("task").is_none() {
            return Err(fail(
                "Specify --branch, --pr, --task, or --checkout local",
                Some("Use --branch <name>, --pr <number>, --task <id>, or --checkout local"),
            ));
        }
    }

    let (agent, prompt) = (given("agent"), given("prompt"));
    if prompt.is_some() && agent.is_none() {
        return Err(fail(
            "--prompt requires --agent",
            Some("Pass --agent <id> alongside --prompt"),
        ));
    }
    if agent.is_some() && prompt.is_none() {
        return Err(fail(
            "--agent requires --prompt",
            Some("Pass --prompt <text> alongside --agent"),
        ));
    }
    if given("effort").is_some() && agent.is_none() {
        return Err(fail(
            "--effort requires --agent",
            Some("Pass --agent <id> alongside --effort"),
        ));
    }
    if given("model").is_some() && agent.is_none() {
        return Err(fail(
            "--model requires --agent",
            Some("Pass --agent <id> alongside --model"),
        ));
    }
    let attachments = invocation.strings("attachment");
    if attachments.as_ref().is_some_and(|a| !a.is_empty()) && agent.is_none() {
        return Err(fail(
            "--attachment requires --agent",
            Some("Attachments are only meaningful when launching an agent"),
        ));
    }

    let host = scope.target(&host_id).await?;
    let name = given("name");
    if !is_session && name.is_none() {
        return Err(fail("--name is required when --project is set", None));
    }
    let attachment_ids = match &attachments {
        Some(paths) => super::handoff::upload(&host.client, paths).await?,
        None => Vec::new(),
    };
    let agents = match (agent, prompt) {
        (Some(agent), Some(prompt)) => {
            let mut launch = json!({ "agent": agent, "prompt": prompt });
            for key in ["model", "effort"] {
                if let Some(value) = string(key) {
                    launch[key] = json!(value);
                }
            }
            if !attachment_ids.is_empty() {
                launch["attachmentIds"] = json!(attachment_ids);
            }
            Some(json!([launch]))
        }
        _ => None,
    };

    let mut input = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            input.insert(key.into(), value);
        }
    };
    if is_session {
        put("name", string("name").map(|n| json!(n)));
        put("agents", agents);
        put("command", string("command").map(|c| json!(c)));
        let result = host
            .client
            .mutation(
                "workspaces.createSession",
                Some(&Value::Object(input)),
                None,
            )
            .await?
            .unwrap_or(Value::Null);
        let (data, web_url) = with_links(env, &result);
        let message = format!(
            "Created session \"{}\" on host {}\n{web_url}",
            interpolate(result["workspace"].get("name")),
            host.host_id
        );
        return Ok(Outcome::Data {
            data: Some(data),
            message: Some(message),
        });
    }

    put("projectId", project.map(|p| json!(p)));
    put("name", name.map(|n| json!(n)));
    if checkout == "local" {
        put("checkout", Some(json!(checkout)));
    }
    put("branch", string("branch").map(|b| json!(b)));
    put("pr", pr.map(crate::output::js_number));
    put("taskId", string("task").map(|t| json!(t)));
    put("baseBranch", string("base-branch").map(|b| json!(b)));
    put(
        "skipBranchPrefix",
        invocation.boolean("skip-branch-prefix").map(|b| json!(b)),
    );
    put("agents", agents);
    put("command", string("command").map(|c| json!(c)));
    put("tags", tags.map(|t| json!(t)));
    let procedure = if checkout == "local" {
        "workspaces.createLocal"
    } else {
        "workspaces.create"
    };
    let result = host
        .client
        .mutation(procedure, Some(&Value::Object(input)), None)
        .await?
        .unwrap_or(Value::Null);
    let (data, web_url) = with_links(env, &result);
    let name = interpolate(result["workspace"].get("name"));
    let summary = if truthy(result.get("alreadyExists")) {
        format!(
            "Reused existing workspace \"{name}\" on host {}",
            host.host_id
        )
    } else {
        format!("Created workspace \"{name}\" on host {}", host.host_id)
    };
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(format!("{summary}\n{web_url}")),
    })
}

pub async fn update(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let id = invocation.arg("id").unwrap_or_default();
    let clear_task = invocation.boolean("clear-task").unwrap_or(false);
    let clear_tags = invocation.boolean("clear-tags").unwrap_or(false);
    let tag = invocation.strings("tag").filter(|t| !t.is_empty());
    if invocation.string("task-id").is_some() && clear_task {
        return Err(fail(
            "Cannot combine --task-id and --clear-task",
            Some("Pass one or the other"),
        ));
    }
    if tag.is_some() && clear_tags {
        return Err(fail(
            "Cannot combine --tag and --clear-tags",
            Some("Pass one or the other"),
        ));
    }
    let task_id = if clear_task {
        Some(Value::Null)
    } else {
        invocation.string("task-id").map(|t| json!(t))
    };
    // --tag replaces the whole set (the host semantic); --clear-tags is [].
    let tags = if clear_tags {
        Some(json!([]))
    } else {
        tag.map(|t| json!(t))
    };
    let name = invocation.string("name");
    if name.is_none() && task_id.is_none() && tags.is_none() {
        return Err(fail(
            "No fields to update",
            Some("Pass --name, --task-id, --clear-task, --tag, or --clear-tags"),
        ));
    }
    let host = scope.target(&scope.workspace_host(invocation)?).await?;
    let mut input = json!({ "id": id });
    if let Some(name) = name {
        input["name"] = json!(name);
    }
    if let Some(task_id) = task_id {
        input["taskId"] = task_id;
    }
    if let Some(tags) = tags {
        input["tags"] = tags;
    }
    let updated = host
        .client
        .mutation("workspace.update", Some(&input), None)
        .await?;
    Ok(Outcome::Data {
        data: updated,
        message: Some(format!("Updated workspace {id}")),
    })
}

enum Archived {
    Deleted(Vec<String>),
    NotFound,
    Failed(String),
}

/// `archiveOne`.
async fn archive_one(client: &Client, id: &str) -> Archived {
    let input = json!({ "id": id });
    let result = match client
        .mutation("workspace.delete", Some(&input), None)
        .await
    {
        Ok(result) => result.unwrap_or(Value::Null),
        Err(error) => return Archived::Failed(error.to_string()),
    };
    let warnings = result["warnings"]
        .as_array()
        .map(|w| w.iter().map(crate::output::js_string).collect())
        .unwrap_or_default();
    if let Some(found) = result.get("found").and_then(Value::as_bool) {
        return if found {
            Archived::Deleted(warnings)
        } else {
            Archived::NotFound
        };
    }
    // Hosts before `found` answer success for any id. A delete only archives the row, so a row
    // that is still missing afterwards never existed.
    match client.query("workspace.get", Some(&input), None).await {
        Ok(_) => Archived::Deleted(warnings),
        Err(error) => {
            let failure = Failure::from(error);
            if target::code(&failure) == Some("NOT_FOUND") {
                Archived::NotFound
            } else {
                Archived::Failed(target::message(&failure))
            }
        }
    }
}

pub async fn archive(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host = scope.target(&scope.workspace_host(invocation)?).await?;
    let ids: Vec<String> = invocation
        .args
        .get("ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(crate::output::js_string)
        .collect();
    let (mut deleted, mut not_found, mut failed, mut warnings) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for id in &ids {
        match archive_one(&host.client, id).await {
            Archived::Deleted(found) => {
                deleted.push(id.clone());
                warnings.extend(found.into_iter().map(|w| format!("{id}: {w}")));
            }
            Archived::NotFound => not_found.push(id.clone()),
            Archived::Failed(reason) => failed.push((id.clone(), reason)),
        }
    }
    let lines: Vec<String> = deleted
        .iter()
        .map(|id| format!("Archived workspace {id}"))
        .chain(warnings.iter().map(|w| format!("Warning: {w}")))
        .chain(
            not_found
                .iter()
                .map(|id| format!("Not found: no workspace {id} on host {}", host.host_id)),
        )
        .chain(
            failed
                .iter()
                .map(|(id, reason)| format!("Failed: {id}: {reason}")),
        )
        .collect();
    let data = json!({
        "deleted": deleted,
        "notFound": not_found,
        "failed": failed.iter().map(|(id, reason)| json!({ "id": id, "reason": reason })).collect::<Vec<_>>(),
        "warnings": warnings,
    });
    if !not_found.is_empty() || !failed.is_empty() {
        let mut error = CliError::new(
            lines.join("\n"),
            (!not_found.is_empty()).then_some(
                "Pass full workspace IDs (organon workspaces list), and --host <id> for a workspace on another machine",
            ),
        );
        error.data = Some(data);
        return Err(error.into());
    }
    let message = if deleted.len() == 1 && warnings.is_empty() {
        format!("Archived workspace {}", deleted[0])
    } else {
        lines.join("\n")
    };
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(message),
    })
}

pub async fn open(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let id = invocation.arg("id").unwrap_or_default();
    let (workspace, _) = scope.workspace(invocation, id).await?;
    let workspace_id = interpolate(workspace.get("id"));
    let (url, web_url) = links(env, &workspace_id);
    let print = invocation.boolean("print").unwrap_or(false);
    if !print {
        super::sessions::open_url(&url)?;
    }
    let message = if print {
        url.clone()
    } else {
        format!(
            "Opening \"{}\" in Organon desktop",
            interpolate(workspace.get("name"))
        )
    };
    Ok(Outcome::Data {
        data: Some(json!({
            "id": workspace.get("id"),
            "name": workspace.get("name"),
            "url": url,
            "webUrl": web_url,
        })),
        message: Some(message),
    })
}
