//! `organon worktrees` (commands/worktrees/). The CLI runs no git: the host lists the worktrees.

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use serde_json::{Value, json};

use super::panes::interpolate;
use super::target::{self, text};
use crate::output::{Outcome, table, truthy};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

const SEE_LIST: &str = "See the project's worktrees: organon worktrees list --project <id>";

fn host_options(cmd: Cmd) -> Cmd {
    cmd.opt(Opt::string("host").desc("Host the project is on (machineId)"))
        .opt(Opt::boolean("local").desc("The project is on this machine (the default)"))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        host_options(
            Cmd::command(
                "list",
                "List a project's git worktrees on a host (default: this machine). `workspaceId` is null for a worktree no workspace tracks yet",
            )
            .opt(Opt::string("project").required().desc("Project ID")),
        ),
        host_options(
            Cmd::command(
                "open",
                "Open an existing git worktree of a project as a workspace, on a host (default: this machine). Returns the workspace that already tracks it, if any",
            )
            .opt(Opt::string("project").required().desc("Project ID"))
            .opt(Opt::string("path").desc(
                "Worktree path. Specify exactly one of --path, --branch or --all",
            ))
            .opt(Opt::string("branch").desc("Branch checked out in the worktree"))
            .opt(Opt::boolean("all").desc(
                "Open every worktree that is not the main checkout and has no workspace",
            )),
        )
        .opt(Opt::boolean("run-setup").desc(
            "Run the project's setup script in a newly opened workspace (off by default; an existing worktree is usually set up)",
        )),
    ]
}

/// `listProjectWorktrees`.
async fn project_worktrees(client: &Client, project_id: &str) -> Result<Vec<Value>, Failure> {
    let input = json!({ "projectId": project_id });
    let result = client
        .query("workspaceCreation.listProjectWorktrees", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    Ok(result["worktrees"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| {
            json!({
                "branch": w.get("branch"),
                "path": w.get("path"),
                "isMain": w.get("isMainWorktree"),
                "hasWorkspace": w.get("hasWorkspace"),
                // Hosts older than this field report only `hasWorkspace`.
                "workspaceId": target::field(w, "workspaceId"),
            })
        })
        .collect())
}

/// `normalizeWorktreePath`: as git reports paths; realpath only resolves on this machine.
fn normalize(path: &str, on_this_machine: bool) -> String {
    let trimmed = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    };
    if !on_this_machine {
        return trimmed.to_owned();
    }
    let absolute = super::skills::resolve_path(trimmed);
    std::fs::canonicalize(&absolute)
        .unwrap_or(absolute)
        .to_string_lossy()
        .into_owned()
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let host = scope.target(&scope.workspace_host(invocation)?).await?;
    let rows = project_worktrees(
        &host.client,
        invocation.string("project").unwrap_or_default(),
    )
    .await?;
    let shown: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut row = row.clone();
            row["workspace"] = match target::field(&row, "workspaceId") {
                Some(id) => id.clone(),
                None if truthy(row.get("hasWorkspace")) => json!("yes"),
                None => json!("-"),
            };
            row["main"] = json!(if truthy(row.get("isMain")) { "yes" } else { "" });
            row
        })
        .collect();
    let text = table(
        &Value::Array(shown),
        &["branch", "path", "main", "workspace"],
        &["BRANCH", "PATH", "MAIN", "WORKSPACE"],
        &[],
    );
    Ok(Outcome::Display {
        data: Value::Array(rows),
        text,
    })
}

pub async fn open(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let path = invocation.string("path").filter(|p| !p.is_empty());
    let branch = invocation.string("branch").filter(|b| !b.is_empty());
    let all = invocation.boolean("all").unwrap_or(false);
    if [path.is_some(), branch.is_some(), all]
        .iter()
        .filter(|s| **s)
        .count()
        != 1
    {
        return Err(CliError::new(
            "Specify exactly one of --path, --branch or --all",
            Some(SEE_LIST),
        )
        .into());
    }
    let explicit = scope.host_filter(invocation)?;
    let on_this_machine = explicit
        .as_deref()
        .is_none_or(|h| h.is_empty() || h == scope.local_host_id);
    if let Some(path) = path
        && !on_this_machine
        && !path.starts_with('/')
    {
        return Err(CliError::new(
            "--path must be absolute on another host",
            Some("Pass the path as `organon worktrees list --host <id>` shows it"),
        )
        .into());
    }
    let host_id = explicit.unwrap_or_else(|| scope.local_host_id.clone());
    let host = scope.target(&host_id).await?;
    let project = invocation.string("project").unwrap_or_default();
    let worktrees = project_worktrees(&host.client, project).await?;
    let run_setup = invocation.boolean("run-setup").unwrap_or(false);
    let open_worktree = async |worktree: &Value| -> Result<Value, Failure> {
        let input = json!({
            "projectId": project,
            "branch": worktree.get("branch"),
            "worktreePath": worktree.get("path"),
            "runSetup": run_setup,
        });
        Ok(host
            .client
            .mutation("workspaces.create", Some(&input), None)
            .await?
            .unwrap_or(Value::Null))
    };
    let entry = |w: &Value| json!({ "branch": w.get("branch"), "path": w.get("path") });
    let with_links = |workspace: &Value, worktree: Value| {
        let (url, web_url) = super::workspaces::links(env, &interpolate(workspace.get("id")));
        json!({ "workspace": workspace, "worktree": worktree, "url": url, "webUrl": web_url })
    };

    if all {
        let (mut opened, mut existed, mut failed) = (Vec::new(), Vec::new(), Vec::new());
        for worktree in &worktrees {
            if truthy(worktree.get("isMain")) || truthy(worktree.get("hasWorkspace")) {
                continue;
            }
            match open_worktree(worktree).await {
                Ok(result) => {
                    let item = with_links(&result["workspace"], entry(worktree));
                    if truthy(result.get("alreadyExists")) {
                        existed.push(item);
                    } else {
                        opened.push(item);
                    }
                }
                Err(error) => failed.push(json!({
                    "worktree": entry(worktree),
                    "error": target::message(&error),
                })),
            }
        }
        let name = |item: &Value| interpolate(item["workspace"].get("name"));
        let branch = |item: &Value| interpolate(item["worktree"].get("branch"));
        let lines: Vec<String> = opened
            .iter()
            .map(|i| format!("Opened {} as workspace \"{}\"", branch(i), name(i)))
            .chain(
                existed
                    .iter()
                    .map(|i| format!("{} is already workspace \"{}\"", branch(i), name(i))),
            )
            .chain(failed.iter().map(|i| {
                format!(
                    "Failed {}: {}",
                    interpolate(i["worktree"].get("path")),
                    interpolate(i.get("error"))
                )
            }))
            .collect();
        let (opened_count, existed_count, failed_count) =
            (opened.len(), existed.len(), failed.len());
        let data = json!({ "opened": opened, "alreadyExisted": existed, "failed": failed });
        if failed_count > 0 {
            let mut error = CliError::new(
                format!(
                    "{failed_count} of {} worktrees failed to open on host {}",
                    failed_count + opened_count + existed_count,
                    host.host_id
                ),
                Some(&lines.join("\n")),
            );
            error.data = Some(data);
            return Err(error.into());
        }
        let total = opened_count + existed_count;
        let message = if total == 0 {
            format!(
                "No worktrees to open on host {}: each one is the main checkout or already a workspace",
                host.host_id
            )
        } else {
            std::iter::once(format!(
                "Opened {opened_count} of {total} worktrees on host {}",
                host.host_id
            ))
            .chain(lines)
            .collect::<Vec<_>>()
            .join("\n")
        };
        return Ok(Outcome::Data {
            data: Some(data),
            message: Some(message),
        });
    }

    let wanted = path.map(|p| normalize(p, on_this_machine));
    let found = worktrees.iter().find(|candidate| match &wanted {
        Some(wanted) => {
            normalize(text(candidate, "path").unwrap_or_default(), on_this_machine) == *wanted
        }
        None => text(candidate, "branch") == branch,
    });
    let Some(worktree) = found else {
        return Err(CliError::new(
            match path {
                Some(path) => format!("No worktree of this project at {path}"),
                None => format!(
                    "No worktree of this project has {} checked out",
                    branch.unwrap_or_default()
                ),
            },
            Some(SEE_LIST),
        )
        .into());
    };
    if truthy(worktree.get("isMain")) {
        return Err(CliError::new(
            format!(
                "{} is the project's main checkout, not a linked worktree",
                interpolate(worktree.get("path"))
            ),
            Some("Use: organon workspaces create --project <id> --checkout local"),
        )
        .into());
    }
    let result = open_worktree(worktree).await?;
    let workspace = &result["workspace"];
    let already = result.get("alreadyExists").cloned().unwrap_or(Value::Null);
    let (name, branch) = (
        interpolate(workspace.get("name")),
        interpolate(worktree.get("branch")),
    );
    let summary = if truthy(Some(&already)) {
        format!(
            "Worktree {branch} is already workspace \"{name}\" on host {}",
            host.host_id
        )
    } else {
        format!(
            "Opened worktree {branch} as workspace \"{name}\" on host {}",
            host.host_id
        )
    };
    let mut data = with_links(workspace, entry(worktree));
    data["alreadyExists"] = already;
    // `{ workspace, worktree, alreadyExists, ...links }`.
    let data = json!({
        "workspace": data["workspace"],
        "worktree": data["worktree"],
        "alreadyExists": data["alreadyExists"],
        "url": data["url"],
        "webUrl": data["webUrl"],
    });
    let message = format!("{summary}\n{}", interpolate(data.get("webUrl")));
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(message),
    })
}
