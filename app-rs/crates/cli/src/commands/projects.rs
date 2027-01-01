//! `organon projects list` (commands/projects/list).

use serde_json::{Value, json};

use super::target::{self, field, text};
use crate::output::{Outcome, table};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![
        Cmd::command("list", "List projects on a host (default: this machine)")
            .opt(Opt::string("host").desc("List projects on a specific host machineId"))
            .opt(Opt::boolean("local").desc("List projects on this machine (the default)")),
    ]
}

/// `a.localeCompare(b)`.
// shortcut: case-insensitive, lowercase first on a tie; ICU's order of punctuation and accents
// is not followed. Upgrade if project names need it.
fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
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
