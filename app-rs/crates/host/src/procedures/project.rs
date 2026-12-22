//! `project` reads (trpc/router/project/project.ts, projects/project-deletion.ts): `list`,
//! `get`, `findBackfillConflict`, `listDeleted` and `deletionImpact` (wave 3a).

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::config::is_uuid;
use super::tag_folders::all_visible;
use super::workspace::json_value;
use super::{Answer, Caller, Ctx, read_db};
use crate::js;
use crate::trpc::{Call, Output};

/// `PROJECT_RESTORE_WINDOW_MS`: 30 days.
const RESTORE_WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The `projects` columns this module reads: (column, key).
const COLUMNS: [(&str, &str); 19] = [
    ("id", "id"),
    ("repo_path", "repoPath"),
    ("created_at", "createdAt"),
    ("repo_provider", "repoProvider"),
    ("repo_owner", "repoOwner"),
    ("repo_name", "repoName"),
    ("repo_url", "repoUrl"),
    ("remote_name", "remoteName"),
    ("worktree_base_dir", "worktreeBaseDir"),
    ("branch_prefix_mode", "branchPrefixMode"),
    ("branch_prefix_custom", "branchPrefixCustom"),
    ("name", "name"),
    ("updated_at", "updatedAt"),
    ("icon", "icon"),
    ("sparse_checkout_paths", "sparseCheckoutPaths"),
    ("naming_instructions", "namingInstructions"),
    ("color", "color"),
    ("deleted_at", "deletedAt"),
    ("deleted_by_user_id", "deletedByUserId"),
];

pub(super) type Row = Map<String, Value>;

pub(super) fn read_projects(
    conn: &Connection,
    filter: &str,
    params: &[&dyn rusqlite::ToSql],
) -> rusqlite::Result<Vec<Row>> {
    let columns: Vec<String> = COLUMNS
        .iter()
        .map(|(c, _)| format!("\"projects\".\"{c}\""))
        .collect();
    let sql = format!(
        "select {} from \"projects\" where {filter}",
        columns.join(", ")
    );
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(params, |r| {
        let mut row = Row::new();
        for (index, (_, key)) in COLUMNS.iter().enumerate() {
            row.insert((*key).to_owned(), json_value(r.get_ref(index)?));
        }
        Ok(row)
    })?;
    rows.collect()
}

pub(super) fn text<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn field(row: &Row, key: &str) -> Value {
    row.get(key).cloned().unwrap_or(Value::Null)
}

/// `row.name || basename(row.repoPath)`.
fn display_name(row: &Row) -> String {
    let name = text(row, "name");
    if name.is_empty() {
        js::basename(text(row, "repoPath"))
    } else {
        name.to_owned()
    }
}

/// `a || b` for two numbers stored as integers.
pub(super) fn or_number(a: &Value, b: &Value) -> Value {
    match a.as_f64() {
        Some(x) if x != 0.0 && !x.is_nan() => a.clone(),
        _ => b.clone(),
    }
}

/// The one string input zod reads as `z.string().uuid()`; anything else is the original's.
pub(super) fn uuid_input(call: &Call, key: &str) -> Option<String> {
    let input = super::input::plain(call).ok()??;
    let id = input.get(key)?.as_str()?;
    is_uuid(id).then(|| id.to_owned())
}

pub async fn list(ctx: Ctx, caller: Caller) -> Answer {
    let viewer = caller.user_id.clone();
    let read = read_db(&ctx, move |conn| {
        let settings = all_visible(conn, viewer.as_deref())?;
        let rows = read_projects(conn, "\"projects\".\"deleted_at\" is null", &[])?;
        Ok((settings, rows))
    })
    .await;
    let Some((settings, rows)) = read else {
        return Answer::Original;
    };
    let out: Vec<Value> = rows
        .iter()
        .map(|row| {
            let id = text(row, "id");
            let tag_settings: Vec<Value> = settings
                .iter()
                .filter(|s| s.scope == id)
                .map(|s| {
                    json!({
                        "tag": s.tag,
                        "displayName": s.display_name,
                        "color": s.color,
                        "tabOrder": s.tab_order,
                    })
                })
                .collect();
            json!({
                "id": id,
                "tagSettings": tag_settings,
                "name": display_name(row),
                "repoPath": field(row, "repoPath"),
                "repoOwner": field(row, "repoOwner"),
                "repoName": field(row, "repoName"),
                "repoUrl": field(row, "repoUrl"),
                "worktreeBaseDir": field(row, "worktreeBaseDir"),
                "icon": field(row, "icon"),
                "color": field(row, "color"),
                "createdAt": field(row, "createdAt"),
                "updatedAt": or_number(&field(row, "updatedAt"), &field(row, "createdAt")),
            })
        })
        .collect();
    Answer::Value(Output::json(Value::Array(out)))
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let read = read_db(&ctx, move |conn| {
        read_projects(
            conn,
            "(\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            &[&id],
        )
    })
    .await;
    let Some(rows) = read else {
        return Answer::Original;
    };
    let Some(row) = rows.into_iter().next() else {
        return Answer::Value(Output::json(Value::Null));
    };
    let Some(sparse) = sparse_checkout_paths(row.get("sparseCheckoutPaths")) else {
        return Answer::Original;
    };
    let repo_path = text(&row, "repoPath").to_owned();
    let exists = tokio::task::spawn_blocking(move || {
        std::fs::metadata(&repo_path).is_ok_and(|m| m.is_dir())
    })
    .await;
    let Ok(exists) = exists else {
        return Answer::Original;
    };
    Answer::Value(Output::json(json!({
        "id": field(&row, "id"),
        "name": display_name(&row),
        "repoPath": field(&row, "repoPath"),
        "repoPathExists": exists,
        "repoOwner": field(&row, "repoOwner"),
        "repoName": field(&row, "repoName"),
        "repoUrl": field(&row, "repoUrl"),
        "worktreeBaseDir": field(&row, "worktreeBaseDir"),
        "branchPrefixMode": field(&row, "branchPrefixMode"),
        "branchPrefixCustom": field(&row, "branchPrefixCustom"),
        "icon": field(&row, "icon"),
        "color": field(&row, "color"),
        "sparseCheckoutPaths": sparse,
        "namingInstructions": field(&row, "namingInstructions"),
    })))
}

/// `parseSparseCheckoutPaths` (workspace-creation/shared/sparse-checkout.ts). `None` when the
/// stored text is not JSON serde reads the way `JSON.parse` does, for the original to answer.
pub(super) fn sparse_checkout_paths(raw: Option<&Value>) -> Option<Vec<String>> {
    let Some(text) = raw.and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return Some(Vec::new());
    };
    let parsed: Value = serde_json::from_str(text).ok()?;
    let Value::Array(items) = parsed else {
        return Some(Vec::new());
    };
    let mut paths: Vec<String> = Vec::new();
    for item in items {
        let Value::String(entry) = item else { continue };
        if let Some(path) = normalize_entry(&entry)
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    Some(paths)
}

/// `normalizeEntry`'s `ok` case; `None` for an empty or unusable entry.
fn normalize_entry(input: &str) -> Option<String> {
    classify_entry(input).ok().flatten()
}

/// `normalizeEntry`: `Ok(Some)` for `ok`, `Ok(None)` for `empty`, `Err` for `invalid`.
pub(super) fn classify_entry(input: &str) -> Result<Option<String>, ()> {
    let trimmed = js::trim(input).replace('\\', "/");
    if trimmed.is_empty() {
        return Ok(None);
    }
    // `^(?:\.?\/)+`, then `\/+$`.
    let mut rest = trimmed.as_str();
    loop {
        if let Some(r) = rest.strip_prefix("./") {
            rest = r;
        } else if let Some(r) = rest.strip_prefix('/') {
            rest = r;
        } else {
            break;
        }
    }
    let stripped = rest.trim_end_matches('/');
    if stripped.is_empty() || stripped == "." {
        return Ok(None);
    }
    let segments: Vec<&str> = stripped.split('/').collect();
    if segments.contains(&"..") || segments.iter().any(|s| s.starts_with('-')) {
        return Err(());
    }
    Ok(Some(stripped.to_owned()))
}

pub async fn find_backfill_conflict(call: Call) -> Answer {
    let Ok(Some(input)) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let id_ok = input
        .get("projectId")
        .and_then(Value::as_str)
        .is_some_and(is_uuid);
    let path_ok = input
        .get("repoPath")
        .and_then(Value::as_str)
        .is_some_and(|p| p.chars().count() >= 1);
    if !(id_ok && path_ok) {
        return Answer::Original;
    }
    Answer::Value(Output::json(json!({ "conflict": null })))
}

pub async fn list_deleted(ctx: Ctx) -> Answer {
    let read = read_db(&ctx, |conn| {
        let rows = read_projects(conn, "\"projects\".\"deleted_at\" is not null", &[])?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(deleted_at) = row.get("deletedAt").and_then(Value::as_i64) else {
                return Err(rusqlite::Error::InvalidQuery);
            };
            let id = text(&row, "id").to_owned();
            let count: i64 = conn.query_row(
                "select count(*) from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"archived_at\" = ?2)",
                rusqlite::params![id, deleted_at],
                |r| r.get(0),
            )?;
            out.push((row, deleted_at, count));
        }
        Ok(out)
    })
    .await;
    let Some(rows) = read else {
        return Answer::Original;
    };
    let out: Vec<Value> = rows
        .into_iter()
        .map(|(row, deleted_at, count)| {
            let id = text(&row, "id");
            json!({
                "id": id,
                "name": deleted_name(text(&row, "name"), text(&row, "repoPath"), id),
                "repoPath": field(&row, "repoPath"),
                "deletedAt": deleted_at,
                "deletedByUserId": field(&row, "deletedByUserId"),
                "purgeAt": deleted_at + RESTORE_WINDOW_MS,
                "workspaceCount": count,
            })
        })
        .collect();
    Answer::Value(Output::json(Value::Array(out)))
}

/// `row.name || row.repoPath.split(/[\\/]/).pop() || row.id`.
fn deleted_name<'a>(name: &'a str, repo_path: &'a str, id: &'a str) -> &'a str {
    let last = repo_path.rsplit(['/', '\\']).next().unwrap_or_default();
    [name, last, id]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

struct Impact {
    id: String,
    name: Value,
    created_by: Value,
    last_activity: i64,
}

pub async fn deletion_impact(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = uuid_input(&call, "projectId") else {
        return Answer::Original;
    };
    let Some(out) = read_db(&ctx, move |conn| read_impact(conn, &id)).await else {
        return Answer::Original;
    };
    Answer::Value(Output::json(Value::Array(out)))
}

/// `readDeletionImpact` (projects/project-deletion.ts).
fn read_impact(conn: &Connection, project_id: &str) -> rusqlite::Result<Vec<Value>> {
    let workspaces: Vec<Impact> = conn
            .prepare(
                "select \"id\", \"name\", \"created_by_user_id\", \"last_activity_at\" from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"archived_at\" is null)",
            )?
            .query_map([project_id], |r| {
                Ok(Impact {
                    id: r.get(0)?,
                    name: json_value(r.get_ref(1)?),
                    created_by: json_value(r.get_ref(2)?),
                    last_activity: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    // (terminal id, workspace id, last attached)
    let mut terminals: Vec<(String, String, i64)> = Vec::new();
    for workspace in &workspaces {
        let mut found: Vec<(String, String, i64)> = conn
                .prepare(
                    "select \"id\", \"origin_workspace_id\", \"last_attached_at\" from \"terminal_sessions\" where (\"terminal_sessions\".\"origin_workspace_id\" = ?1 and \"terminal_sessions\".\"status\" = 'active' and \"terminal_sessions\".\"dispose_requested_at\" is null)",
                )?
                .query_map([&workspace.id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<i64>>(2)?.unwrap_or(0)))
                })?
                .collect::<rusqlite::Result<_>>()?;
        terminals.append(&mut found);
    }
    // terminal id -> last event
    let mut agents: Vec<(String, i64)> = Vec::new();
    for (terminal, _, _) in &terminals {
        let found: Option<i64> = conn
                .query_row(
                    "select \"last_event_at\" from \"terminal_agent_bindings\" where (\"terminal_agent_bindings\".\"terminal_id\" = ?1 and \"terminal_agent_bindings\".\"ended_at\" is null)",
                    [terminal],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .map(|v| Some(v.unwrap_or(0)))
                .or_else(|e| match e {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })?;
        if let Some(at) = found {
            agents.push((terminal.clone(), at));
        }
    }
    Ok(workspaces
        .into_iter()
        .map(|w| {
            let own: Vec<&(String, String, i64)> =
                terminals.iter().filter(|t| t.1 == w.id).collect();
            let own_agents: Vec<i64> = own
                .iter()
                .filter_map(|t| agents.iter().find(|a| a.0 == t.0).map(|a| a.1))
                .collect();
            let last = own
                .iter()
                .map(|t| t.2)
                .chain(own_agents.iter().copied())
                .fold(w.last_activity, i64::max);
            json!({
                "workspaceId": w.id,
                "name": w.name,
                "createdByUserId": w.created_by,
                "runningTerminalCount": own.len(),
                "runningAgentCount": own_agents.len(),
                "lastActiveAt": if last > 0 { json!(last) } else { Value::Null },
            })
        })
        .collect())
}

/// `git rev-parse --show-toplevel` in `path` (`readGitToplevel`): `Ok(None)` when git says
/// it is not a repository, `Err` when git could not be run.
async fn git_toplevel(path: &str) -> Result<Option<String>, ()> {
    let output = crate::git_binary::command()
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(path)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| ())?;
    if !output.status.success() {
        return Ok(None);
    }
    let out = String::from_utf8(output.stdout).map_err(|_| ())?;
    Ok(Some(out.strip_suffix('\n').unwrap_or(&out).to_owned()))
}

/// Whether `path` or a folder above it has a `.git` entry: git failing there is not the
/// "not a repository" the original reads as `needsGitInit` (an unreadable repository answers
/// `FORBIDDEN` there).
pub(super) fn git_entry_above(path: &str) -> bool {
    let mut dir = std::path::PathBuf::from(path);
    loop {
        if std::fs::symlink_metadata(dir.join(".git")).is_ok() {
            return true;
        }
        if !dir.pop() {
            return false;
        }
    }
}

/// `findChildRepos` (project/utils/find-child-repos.ts): repositories below `root`, two levels
/// down, at most 200, sorted as JavaScript sorts strings. `None` for a name that is not UTF-8.
fn find_child_repos(root: &str) -> Option<Vec<String>> {
    fn subdirs(dir: &str) -> Option<Vec<String>> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Some(Vec::new());
        };
        let mut out = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name().into_string().ok()?;
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && !name.starts_with('.') && name != "node_modules" {
                out.push(crate::node_path::join(&[dir, &name]));
            }
        }
        out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        Some(out)
    }
    let sorted = |mut v: Vec<String>| {
        v.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        v
    };
    let mut found = Vec::new();
    let mut level = vec![root.to_owned()];
    for _depth in 1..=2 {
        if level.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for dir in &level {
            for child in subdirs(dir)? {
                if std::fs::metadata(format!("{child}/.git")).is_ok() {
                    found.push(child);
                    if found.len() >= 200 {
                        return Some(sorted(found));
                    }
                } else {
                    next.push(child);
                }
            }
        }
        level = next;
    }
    Some(sorted(found))
}

/// `project.findByPath` without the cloud: a folder that is not a repository, or a repository
/// whose project is on this host, or (without `walkAllRemotes`) one that is not. Walking the
/// cloud's remotes is the original's.
pub async fn find_by_path(ctx: Ctx, call: Call) -> Answer {
    let Ok(Some(input)) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let Some(input) = input.as_object() else {
        return Answer::Original;
    };
    if input
        .keys()
        .any(|k| !["repoPath", "walkAllRemotes", "expectedRemoteUrl"].contains(&k.as_str()))
    {
        return Answer::Original;
    }
    let Some(repo_path) = input
        .get("repoPath")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty() && p.starts_with('/'))
        .map(str::to_owned)
    else {
        return Answer::Original;
    };
    let walk_all = match input.get("walkAllRemotes") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Answer::Original,
    };
    let expected = match input.get("expectedRemoteUrl") {
        None => None,
        Some(Value::String(url)) => Some(url.clone()),
        Some(_) => return Answer::Original,
    };
    // `validateDirectoryPath`: anything but a directory is the original's error to give.
    if !std::fs::metadata(&repo_path).is_ok_and(|m| m.is_dir())
        || std::fs::read_dir(&repo_path).is_err()
    {
        return Answer::Original;
    }
    let Ok(root) = git_toplevel(&repo_path).await else {
        return Answer::Original;
    };
    let Some(git_root) = root else {
        if git_entry_above(&repo_path) {
            return Answer::Original;
        }
        let path = repo_path.clone();
        let Ok(Some(children)) = tokio::task::spawn_blocking(move || find_child_repos(&path)).await
        else {
            return Answer::Original;
        };
        return Answer::Value(Output::json(json!({
            "candidates": [],
            "cloudErrors": [],
            "needsGitInit": true,
            "childRepoPaths": children,
        })));
    };
    let expected_url = if walk_all {
        match expected
            .as_deref()
            .map(crate::github_remote::parse_github_remote)
        {
            Some(Some(parsed)) if parsed.url.is_ascii() => Some(parsed.url.to_lowercase()),
            Some(Some(_)) => return Answer::Original,
            _ => None,
        }
    } else {
        None
    };
    let root_for_query = git_root.clone();
    let read = read_db(&ctx, move |conn| {
        read_projects(
            conn,
            "(\"projects\".\"repo_path\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            &[&root_for_query],
        )
    })
    .await;
    let Some(rows) = read else {
        return Answer::Original;
    };
    let Some(row) = rows.into_iter().next() else {
        if walk_all {
            return Answer::Original;
        }
        return Answer::Value(Output::json(json!({ "candidates": [], "cloudErrors": [] })));
    };
    let repo_url = row.get("repoUrl").and_then(Value::as_str);
    if repo_url.is_some_and(|u| !u.is_ascii()) {
        return Answer::Original;
    }
    let matches = match (&expected_url, repo_url) {
        (Some(expected), Some(url)) => url.to_lowercase() == *expected,
        _ => false,
    };
    let name = [text(&row, "name"), text(&row, "repoName")]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or_else(|| js::basename(&git_root), str::to_owned);
    Answer::Value(Output::json(json!({
        "candidates": [{
            "id": field(&row, "id"),
            "name": name,
            "repoCloneUrl": repo_url,
            "source": "local-path",
            "matchesExpected": matches,
        }],
        "cloudErrors": [],
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_paths_follow_normalize_entry() {
        let raw = json!(
            r#"["./web/", "web", " ..\\x ", "-flag", "a\\b/", 5, "", ".", "x/-y", "deep/one//", "/./lead"]"#
        );
        assert_eq!(
            sparse_checkout_paths(Some(&raw)),
            Some(vec![
                "web".to_owned(),
                "a/b".to_owned(),
                "deep/one".to_owned(),
                "lead".to_owned()
            ])
        );
        assert_eq!(sparse_checkout_paths(None), Some(Vec::new()));
        assert_eq!(
            sparse_checkout_paths(Some(&json!("{\"a\":1}"))),
            Some(Vec::new())
        );
        assert_eq!(sparse_checkout_paths(Some(&json!("{oops"))), None);
    }

    #[test]
    fn names_fall_back_as_the_original_does() {
        let row = |name: &str, path: &str| -> Row {
            let mut r = Row::new();
            r.insert("name".into(), json!(name));
            r.insert("repoPath".into(), json!(path));
            r
        };
        assert_eq!(display_name(&row("", "/a/repo/")), "repo");
        assert_eq!(display_name(&row("Named", "/a/repo")), "Named");
        assert_eq!(deleted_name("", "/a/repo", "id"), "repo");
        assert_eq!(deleted_name("", "/a/repo/", "id"), "id");
        assert_eq!(deleted_name("", "C:\\a\\win", "id"), "win");
        assert_eq!(deleted_name("Kept", "/a/repo/", "id"), "Kept");
    }

    #[test]
    fn deletion_impact_counts_running_terminals_and_agents() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "create table workspaces (id text primary key, project_id text, name text not null,
                created_by_user_id text, last_activity_at integer, archived_at integer);
             create table terminal_sessions (id text primary key, origin_workspace_id text,
                status text not null, last_attached_at integer, dispose_requested_at integer);
             create table terminal_agent_bindings (terminal_id text primary key,
                last_event_at integer not null, ended_at integer);
             insert into workspaces values
                ('w1', 'p', 'busy', 'u1', 500, null), ('w2', 'p', 'quiet', null, null, null),
                ('w3', 'p', 'agent', 'u2', 100, null), ('w4', 'p', 'archived', null, 900, 1),
                ('w5', 'other', 'elsewhere', null, 1, null);
             insert into terminal_sessions values
                ('t1', 'w1', 'active', 900, null), ('t2', 'w1', 'active', 9999, 1),
                ('t3', 'w1', 'exited', 9999, null), ('t4', 'w3', 'active', null, null),
                ('t5', 'w3', 'active', 50, null);
             insert into terminal_agent_bindings values
                ('t1', 1000, null), ('t3', 9999, null), ('t4', 2000, null), ('t5', 9999, 1);",
        )?;
        assert_eq!(
            read_impact(&conn, "p")?,
            vec![
                json!({"workspaceId": "w1", "name": "busy", "createdByUserId": "u1",
                    "runningTerminalCount": 1, "runningAgentCount": 1, "lastActiveAt": 1000}),
                json!({"workspaceId": "w2", "name": "quiet", "createdByUserId": null,
                    "runningTerminalCount": 0, "runningAgentCount": 0, "lastActiveAt": null}),
                json!({"workspaceId": "w3", "name": "agent", "createdByUserId": "u2",
                    "runningTerminalCount": 2, "runningAgentCount": 1, "lastActiveAt": 2000}),
            ]
        );
        Ok(())
    }

    #[test]
    fn a_zero_update_time_falls_back_to_the_creation_time() {
        assert_eq!(or_number(&json!(0), &json!(5)), json!(5));
        assert_eq!(or_number(&json!(7), &json!(5)), json!(7));
    }
}
