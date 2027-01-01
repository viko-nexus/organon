//! `organon projects` (commands/projects/).

use organon_host_client::CliError;
use serde_json::{Value, json};

use super::target::{self, field, text};
use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Arg, Cmd, Opt};
use crate::{Env, Failure};

fn host_cmd(name: &'static str, description: &'static str) -> Cmd {
    Cmd::command(name, description)
        .opt(Opt::string("host").desc("Target host machineId (required unless --local)"))
        .opt(Opt::boolean("local").desc("Target this machine (required unless --host)"))
}

pub fn specs() -> Vec<Cmd> {
    vec![
        host_cmd("create", "Create a project on a host")
            .opt(Opt::string("name").required().desc("Project name"))
            .opt(Opt::string("clone").desc(
                "Git remote URL to clone (requires --parent-dir). Mutually exclusive with --import",
            ))
            .opt(
                Opt::string("parent-dir")
                    .desc("Parent directory the cloned repo lands in (required with --clone)"),
            )
            .opt(Opt::string("import").desc(
                "Existing local repo path on the target host. Mutually exclusive with --clone",
            )),
        Cmd::command("list", "List projects on a host (default: this machine)")
            .opt(Opt::string("host").desc("List projects on a specific host machineId"))
            .opt(Opt::boolean("local").desc("List projects on this machine (the default)")),
        host_cmd(
            "setup",
            "Adopt an existing project on a host (clone its repo or import a folder)",
        )
        .arg(Arg::positional("id", "Project UUID to adopt"))
        .opt(Opt::string("project").desc("Project UUID to adopt"))
        .opt(
            Opt::string("path")
                .desc("Existing local repo path on the target host (alias for --import)"),
        )
        .opt(
            Opt::string("parent-dir")
                .desc("Parent directory to clone the project's repo into (clone mode)"),
        )
        .opt(
            Opt::string("import").desc("Existing local repo path on the target host (import mode)"),
        )
        .opt(
            Opt::boolean("allow-relocate").desc(
                "Permit re-importing at a different path if the project is already set up here",
            ),
        )
        .opt(
            Opt::string("repo-url")
                .desc("Repo clone URL, when the target host doesn't know the project yet"),
        )
        .opt(Opt::string("name").desc("Project name, when the target host doesn't know it yet")),
    ]
}

fn given<'a>(invocation: &'a Invocation<'_>, name: &str) -> Option<&'a str> {
    invocation.string(name).filter(|v| !v.is_empty())
}

pub async fn create(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    let (clone, import) = (given(invocation, "clone"), given(invocation, "import"));
    let parent_dir = given(invocation, "parent-dir");
    if clone.is_some() == import.is_some() {
        return Err(CliError::new(
            "Specify exactly one of --clone or --import",
            Some("Use --clone <url> --parent-dir <path> or --import <path>"),
        )
        .into());
    }
    if clone.is_some() && parent_dir.is_none() {
        return Err(CliError::new(
            "--clone requires --parent-dir",
            Some("Pass --parent-dir <path> alongside --clone"),
        )
        .into());
    }
    if import.is_some() && parent_dir.is_some() {
        return Err(CliError::new(
            "--parent-dir cannot be used with --import",
            Some("--import takes the full repo path"),
        )
        .into());
    }
    let host = scope.target(&scope.require_host(invocation)?).await?;
    let mode = match clone {
        Some(url) => json!({ "kind": "clone", "parentDir": parent_dir, "url": url }),
        None => json!({ "kind": "importLocal", "repoPath": import }),
    };
    let name = invocation.string("name").unwrap_or_default();
    let input = json!({ "name": name, "mode": mode });
    let result = host
        .client
        .mutation("project.create", Some(&input), None)
        .await?;
    Ok(Outcome::Data {
        data: result,
        message: Some(format!(
            "Created project \"{name}\" on host {}",
            host.host_id
        )),
    })
}

/// `findProject`.
async fn find_project(
    client: &organon_host_client::trpc::Client,
    project_id: &str,
) -> Result<Option<Value>, Failure> {
    let projects = client.query("project.list", None, None).await?;
    Ok(projects
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find(|p| text(p, "id") == Some(project_id)))
        .cloned())
}

pub async fn setup(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let option = invocation.string("project");
    let positional = invocation.arg("id");
    if option.is_some() && positional.is_some() {
        return Err(CliError::new(
            "Project ID specified twice",
            Some("Use either --project <projectId> or the positional project ID, not both."),
        )
        .into());
    }
    let Some(project_id) = option.or(positional).filter(|p| !p.is_empty()) else {
        return Err(CliError::new(
            "Project ID required",
            Some("Pass --project <projectId>, or provide the project ID as the first argument."),
        )
        .into());
    };
    let scope = target::scope(env, ctx)?;
    if given(invocation, "path").is_some() && given(invocation, "import").is_some() {
        return Err(CliError::new(
            "Pass either --path or --import, not both",
            Some("--path is an alias for --import."),
        )
        .into());
    }
    // `options.path ?? options.import`.
    let import_path = invocation.string("path").or(invocation.string("import"));
    let parent_dir = given(invocation, "parent-dir");
    let importing = import_path.is_some_and(|p| !p.is_empty());
    if parent_dir.is_some() == importing {
        return Err(CliError::new(
            "Specify exactly one of --parent-dir or --path",
            Some("Use --parent-dir <path> to clone, or --path <path> to register an existing folder."),
        )
        .into());
    }
    let allow_relocate = invocation.boolean("allow-relocate").unwrap_or(false);
    if allow_relocate && !importing {
        return Err(CliError::new(
            "--allow-relocate only applies to --path",
            Some("Drop --allow-relocate, or switch to --path <path>."),
        )
        .into());
    }
    let host = scope.target(&scope.require_host(invocation)?).await?;
    let mode = match parent_dir {
        Some(parent_dir) => json!({ "kind": "clone", "parentDir": parent_dir }),
        None => {
            json!({ "kind": "import", "repoPath": import_path, "allowRelocate": allow_relocate })
        }
    };

    // Projects are host-owned: a host that has never seen this project cannot learn its repo.
    // Explicit flags first, then this machine's own row, and no origin when the target has it.
    let mut input = json!({ "projectId": project_id });
    let (repo_url, name) = (invocation.string("repo-url"), invocation.string("name"));
    if repo_url.is_some_and(|u| !u.is_empty()) || name.is_some_and(|n| !n.is_empty()) {
        let mut origin = json!({ "repoCloneUrl": repo_url });
        if let Some(name) = name {
            origin["name"] = json!(name);
        }
        input["origin"] = origin;
    } else if find_project(&host.client, project_id).await?.is_none() {
        let source = if host.host_id == scope.local_host_id {
            None
        } else {
            match scope.target(&scope.local_host_id).await {
                Ok(local) => find_project(&local.client, project_id).await.ok().flatten(),
                Err(_) => None,
            }
        };
        let Some(source) = source else {
            return Err(CliError::new(
                format!("Host {} doesn't have project {project_id}", host.host_id),
                Some("Pass --repo-url <url> (and --name <name>) so the host knows what to set up."),
            )
            .into());
        };
        let mut origin = json!({});
        for (from, to) in [("repoUrl", "repoCloneUrl"), ("name", "name")] {
            if let Some(value) = source.get(from) {
                origin[to] = value.clone();
            }
        }
        input["origin"] = origin;
    }
    input["mode"] = mode;
    let result = host
        .client
        .mutation("project.setup", Some(&input), None)
        .await?;
    Ok(Outcome::Data {
        data: result,
        message: Some(format!(
            "Set up project {project_id} on host {}",
            host.host_id
        )),
    })
}

/// `a.localeCompare(b)`.
// shortcut: case-insensitive, lowercase first on a tie; ICU's order of punctuation and accents
// is not followed. Upgrade if project names need it.
pub(super) fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let scope = target::resolve(env, invocation).await?;
    // `resolveHostFilter(...) ?? getHostId()`.
    let host_id = scope.workspace_host(invocation)?;
    let host = scope.target(&host_id).await?;
    let projects = host.client.query("project.list", None, None).await?;
    let mut rows: Vec<Value> = projects
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|project| {
            json!({
                "name": project.get("name"),
                "repo": field(project, "repoUrl").cloned().unwrap_or_else(|| json!("-")),
                "path": project.get("repoPath"),
                "id": project.get("id"),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        locale_compare(
            text(a, "name").unwrap_or_default(),
            text(b, "name").unwrap_or_default(),
        )
    });
    let data = Value::Array(rows);
    let text = table(
        &data,
        &["name", "repo", "path", "id"],
        &["NAME", "REPO", "PATH", "ID"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_locale_compare_sorts_them() {
        let mut names = vec!["beta", "Alpha", "alpha", "Gamma"];
        names.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(names, ["alpha", "Alpha", "beta", "Gamma"]);
    }
}
