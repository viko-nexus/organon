//! `pullRequests` calls that need no GitHub call (trpc/router/pull-requests, wave 5-1):
//! `historyByWorkspaces`, `getLinkedWorkspace` and `unlinkFromWorkspace`, and `git.getPullRequest`
//! and `git.getCheckJobLogs`, which read a workspace's linked pull request. The pull request
//! runtime keeps no copy of the rows they read or write, so its sweep reads what is written here.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::ValueRef};
use serde_json::{Value, json};

use super::project_create::{remote_urls, run};
use super::{Answer, Ctx, read_db, write_db};
use crate::github_remote::{GitHubRemote, parse_github_remote};
use crate::trpc::{Call, Output, procedure_error};

/// `Number.MAX_SAFE_INTEGER`: past it a JavaScript number is not the integer SQLite holds.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

const HISTORY_SQL: &str = "select \"workspace_pull_requests\".\"workspace_id\", \"workspace_pull_requests\".\"linked_at\", \"workspaces\".\"pull_request_id\", \"pull_requests\".\"id\", \"pull_requests\".\"repo_owner\", \"pull_requests\".\"repo_name\", \"pull_requests\".\"pr_number\", \"pull_requests\".\"url\", \"pull_requests\".\"title\", \"pull_requests\".\"state\", \"pull_requests\".\"is_draft\", \"pull_requests\".\"head_branch\", \"pull_requests\".\"review_decision\", \"pull_requests\".\"checks_status\", \"pull_requests\".\"merged_at\", \"pull_requests\".\"updated_at\" from \"workspace_pull_requests\" inner join \"pull_requests\" on \"workspace_pull_requests\".\"pull_request_id\" = \"pull_requests\".\"id\" inner join \"workspaces\" on \"workspace_pull_requests\".\"workspace_id\" = \"workspaces\".\"id\" where \"workspace_pull_requests\".\"workspace_id\" in";

fn text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Text(bytes) => String::from_utf8(bytes.to_vec()).ok(),
        _ => None,
    }
}

fn int(value: ValueRef<'_>) -> Option<i64> {
    match value {
        ValueRef::Integer(i) if i.unsigned_abs() <= MAX_SAFE.unsigned_abs() => Some(i),
        _ => None,
    }
}

fn nullable<T>(value: ValueRef<'_>, read: fn(ValueRef<'_>) -> Option<T>) -> Option<Option<T>> {
    match value {
        ValueRef::Null => Some(None),
        other => read(other).map(Some),
    }
}

/// `coercePullRequestState`, `coerceReviewDecision` and `coerceChecksStatus`.
fn one_of(value: Option<&str>, known: &[&str], fallback: Value) -> Value {
    value
        .filter(|v| known.contains(v))
        .map_or(fallback, |v| json!(v))
}

struct Entry {
    is_current: bool,
    linked_at: i64,
    json: Value,
}

/// The history rows by workspace, in the order SQLite gives them; `None` for a value the
/// original reads its own way (a text where a number is kept, a number past the safe range).
fn history_rows(
    conn: &Connection,
    ids: &[String],
) -> rusqlite::Result<Option<HashMap<String, Vec<Entry>>>> {
    let sql = format!("{HISTORY_SQL} ({})", vec!["?"; ids.len()].join(", "));
    let mut select = conn.prepare(&sql)?;
    let mut rows = select.query(params_from_iter(ids))?;
    let mut by_workspace: HashMap<String, Vec<Entry>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let at = |i: usize| row.get_ref(i);
        let entry = (|| -> rusqlite::Result<Option<(String, Entry)>> {
            let Some(workspace_id) = text(at(0)?) else {
                return Ok(None);
            };
            let Some(linked_at) = int(at(1)?) else {
                return Ok(None);
            };
            let (Some(current), Some(id)) = (nullable(at(2)?, text), text(at(3)?)) else {
                return Ok(None);
            };
            let strings = [4, 5, 7, 8, 9, 11].map(|i| at(i).map(text));
            let [owner, name, url, title, state, head] = strings;
            let (Some(owner), Some(name), Some(url), Some(title), Some(state), Some(head)) =
                (owner?, name?, url?, title?, state?, head?)
            else {
                return Ok(None);
            };
            let (Some(number), Some(updated_at)) = (int(at(6)?), int(at(15)?)) else {
                return Ok(None);
            };
            // `integer({ mode: "boolean" })` reads `Number(value) === 1`.
            let ValueRef::Integer(draft) = at(10)? else {
                return Ok(None);
            };
            let (Some(review), Some(checks), Some(merged_at)) = (
                nullable(at(12)?, text),
                nullable(at(13)?, text),
                nullable(at(14)?, int),
            ) else {
                return Ok(None);
            };
            let is_current = current.as_deref() == Some(id.as_str());
            let json = json!({
                "repoOwner": owner,
                "repoName": name,
                "number": number,
                "url": url,
                "title": title,
                "state": one_of(Some(&state), &["merged", "closed", "draft", "queued"], json!("open")),
                "isDraft": draft == 1,
                "headBranch": head,
                "reviewDecision": one_of(review.as_deref(), &["approved", "changes_requested", "pending"], Value::Null),
                "checksStatus": one_of(checks.as_deref(), &["success", "failure", "pending"], json!("none")),
                "mergedAt": merged_at,
                "updatedAt": updated_at,
                "linkedAt": linked_at,
                "isCurrent": is_current,
            });
            Ok(Some((
                workspace_id,
                Entry {
                    is_current,
                    linked_at,
                    json,
                },
            )))
        })()?;
        let Some((workspace_id, entry)) = entry else {
            return Ok(None);
        };
        by_workspace.entry(workspace_id).or_default().push(entry);
    }
    Ok(Some(by_workspace))
}

/// `getPullRequestHistoryByWorkspaces`: per workspace asked for, the current link first, then
/// the newest link first; equal ones keep SQLite's order, as a stable sort does.
fn workspace_ids(call: &Call) -> Option<Vec<String>> {
    super::input::object(call).and_then(|input| {
        input
            .get("workspaceIds")?
            .as_array()?
            .iter()
            .map(|id| id.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    })
}

/// `getByWorkspaces`: the stored links, and why they may have stopped updating.
pub async fn get_by_workspaces(ctx: Ctx, call: Call) -> Answer {
    let (Some(runtime), Some(ids)) = (super::pull_request_runtime(&ctx), workspace_ids(&call))
    else {
        return Answer::Original;
    };
    let Some(workspaces) = runtime.pull_requests_by_workspaces(ids).await else {
        return Answer::Original;
    };
    Answer::Value(Output::json(
        json!({ "workspaces": workspaces, "github": runtime.github_status() }),
    ))
}

pub async fn refresh_by_workspaces(ctx: Ctx, call: Call) -> Answer {
    let (Some(runtime), Some(ids)) = (super::pull_request_runtime(&ctx), workspace_ids(&call))
    else {
        return Answer::Original;
    };
    runtime.refresh_by_workspaces(ids).await;
    Answer::Value(Output::json(json!({ "ok": true })))
}

pub async fn history_by_workspaces(ctx: Ctx, call: Call) -> Answer {
    let Some(ids) = workspace_ids(&call) else {
        return Answer::Original;
    };
    if ids.is_empty() {
        return Answer::Value(Output::json(json!({ "workspaces": [] })));
    }
    let read_ids = ids.clone();
    let Some(Some(mut by_workspace)) =
        read_db(&ctx, move |conn| history_rows(conn, &read_ids)).await
    else {
        return Answer::Original;
    };
    for entries in by_workspace.values_mut() {
        entries.sort_by(|a, b| {
            b.is_current
                .cmp(&a.is_current)
                .then(b.linked_at.cmp(&a.linked_at))
        });
    }
    let workspaces: Vec<Value> = ids
        .into_iter()
        .map(|id| {
            let entries: Vec<&Value> = by_workspace
                .get(&id)
                .map(|list| list.iter().map(|e| &e.json).collect())
                .unwrap_or_default();
            json!({ "workspaceId": id, "pullRequests": entries })
        })
        .collect();
    Answer::Value(Output::json(json!({ "workspaces": workspaces })))
}

/// `resolveGithubRepo` past the project read: the live remote, preferring the project's own
/// remote, then `origin`, then the first GitHub one. `Ok(None)` where the original throws (no
/// repository there, no GitHub remote), `Err` for what it would read its own way.
pub(super) async fn github_repo(
    path: &str,
    remote_name: Option<&str>,
) -> Result<Option<GitHubRemote>, ()> {
    Ok(github_repo_and_root(path, remote_name)
        .await?
        .map(|(repo, _)| repo))
}

/// As `github_repo`, with the repository's top folder (`repoPath`), where `execGh` runs `gh`.
pub(super) async fn github_repo_and_root(
    path: &str,
    remote_name: Option<&str>,
) -> Result<Option<(GitHubRemote, String)>, ()> {
    let Ok(root) = run(path, &["rev-parse", "--show-toplevel"]).await else {
        return Ok(None);
    };
    let root = root.strip_suffix('\n').unwrap_or(&root);
    if root.is_empty() {
        return Err(());
    }
    let output = run(root, &["config", "--get-regexp", r"^remote\..*\.url$"])
        .await
        .unwrap_or_default();
    let remotes: Vec<(String, GitHubRemote)> = remote_urls(&output)
        .into_iter()
        .filter_map(|(name, url)| parse_github_remote(&url).map(|p| (name, p)))
        .collect();
    let named = |wanted: &str| remotes.iter().find(|(n, _)| n == wanted).map(|(_, p)| p);
    Ok(remote_name
        .filter(|n| !n.is_empty())
        .and_then(named)
        .or_else(|| named("origin"))
        .or_else(|| remotes.first().map(|(_, p)| p))
        .cloned()
        .map(|repo| (repo, root.to_owned())))
}

/// `getLocalProject`: a live project's folder and chosen remote, `Some(None)` for none; `None`
/// when the database cannot be read.
pub(super) async fn live_project(
    ctx: &Ctx,
    project_id: String,
) -> Option<Option<(String, Option<String>)>> {
    read_db(ctx, move |conn| {
        conn.query_row(
            "select \"repo_path\", \"remote_name\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            [&project_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()
    })
    .await
}

/// `findLinkedWorkspaceIds(findPullRequestRows(...))`, or the project's own rows when its
/// repository is not known: the live workspace pointing at the pull request with the latest
/// activity.
fn linked_workspace(
    conn: &Connection,
    project_id: &str,
    number: i64,
    repo: Option<&GitHubRemote>,
) -> rusqlite::Result<Option<String>> {
    let rows: Vec<String> = match repo {
        Some(repo) => {
            let mut select = conn.prepare(
                "select \"id\", \"state\", \"is_draft\", \"merged_at\" from \"pull_requests\" where (\"pull_requests\".\"repo_provider\" = ?1 and lower(\"pull_requests\".\"repo_owner\") = ?2 and lower(\"pull_requests\".\"repo_name\") = ?3 and \"pull_requests\".\"pr_number\" = ?4)",
            )?;
            select
                .query_map(
                    params![
                        "github",
                        repo.owner.to_ascii_lowercase(),
                        repo.name.to_ascii_lowercase(),
                        number
                    ],
                    |r| r.get(0),
                )?
                .collect::<rusqlite::Result<_>>()?
        }
        None => {
            let mut select = conn.prepare(
                "select \"id\", \"state\", \"is_draft\", \"merged_at\" from \"pull_requests\" where (\"pull_requests\".\"project_id\" = ?1 and \"pull_requests\".\"pr_number\" = ?2)",
            )?;
            select
                .query_map(params![project_id, number], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        }
    };
    if rows.is_empty() {
        return Ok(None);
    }
    let sql = format!(
        "select \"id\" from \"workspaces\" where (\"workspaces\".\"pull_request_id\" in ({}) and \"workspaces\".\"archived_at\" is null) order by coalesce(\"workspaces\".\"last_activity_at\", \"workspaces\".\"updated_at\") desc, \"workspaces\".\"created_at\" desc",
        vec!["?"; rows.len()].join(", ")
    );
    conn.query_row(&sql, params_from_iter(&rows), |r| r.get(0))
        .optional()
}

/// `getLinkedWorkspace`. A repository that cannot be read falls back to the project's own rows,
/// as the original's `catch` does.
pub async fn get_linked_workspace(ctx: Ctx, call: Call) -> Answer {
    let Some(input) = super::input::object(&call) else {
        return Answer::Original;
    };
    let (Some(project_id), Some(number)) = (
        input
            .get("projectId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        input
            .get("prNumber")
            .and_then(Value::as_i64)
            .filter(|n| (1..=MAX_SAFE).contains(n)),
    ) else {
        return Answer::Original;
    };
    let Some(project) = live_project(&ctx, project_id.clone()).await else {
        return Answer::Original;
    };
    let repo = match project {
        Some((path, remote)) if !path.is_empty() => {
            match github_repo(&path, remote.as_deref()).await {
                Ok(repo) => repo,
                Err(()) => return Answer::Original,
            }
        }
        _ => None,
    };
    // JavaScript lower-cases past ASCII as SQLite's `lower` does not; that match is the original's.
    if repo
        .as_ref()
        .is_some_and(|r| !r.owner.is_ascii() || !r.name.is_ascii())
    {
        return Answer::Original;
    }
    let Some(workspace_id) = read_db(&ctx, move |conn| {
        linked_workspace(conn, &project_id, number, repo.as_ref())
    })
    .await
    else {
        return Answer::Original;
    };
    Answer::Value(Output::json(json!({ "workspaceId": workspace_id })))
}

/// `unlinkWorkspacePullRequest`: "Remove PR Link". The removed pull request is kept as
/// suppressed, so the sweep does not link it again while its branch still matches.
pub async fn unlink_from_workspace(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = super::workspace::input_string(&call, "workspaceId") else {
        return Answer::Original;
    };
    let written = write_db(&ctx, move |tx| {
        let current: Option<Option<String>> = tx
            .query_row(
                "select \"pull_request_id\" from \"workspaces\" where \"workspaces\".\"id\" = ?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(pull_request) = current.flatten().filter(|p| !p.is_empty()) {
            tx.execute(
                "update \"workspaces\" set \"pull_request_id\" = null, \"suppressed_pull_request_id\" = ?1 where \"workspaces\".\"id\" = ?2",
                params![pull_request, id],
            )?;
        }
        Ok(())
    })
    .await;
    match written {
        Some(()) => Answer::Value(Output::json(json!({ "ok": true }))),
        None => Answer::Original,
    }
}

/// A workspace's linked pull request, as the database has it.
enum Linked<T> {
    NoWorkspace,
    NoPullRequest,
    Found(T),
}

/// `None` for a database this cannot read and for a link to a row that is gone, whose error is the
/// original's to write.
async fn linked<T: Send + 'static>(
    ctx: &Ctx,
    workspace_id: String,
    columns: &'static str,
    read: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T> + Send + 'static,
) -> Option<Linked<T>> {
    read_db(ctx, move |conn| {
        let link: Option<Option<String>> = conn
            .query_row(
                "select pull_request_id from workspaces where id = ?1",
                [&workspace_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(link) = link else {
            return Ok(Linked::NoWorkspace);
        };
        let Some(id) = link.filter(|id| !id.is_empty()) else {
            return Ok(Linked::NoPullRequest);
        };
        let sql = format!("select {columns} from pull_requests where id = ?1");
        conn.query_row(&sql, [id], read).map(Linked::Found)
    })
    .await
}

/// The checks the pull request runtime stored, under the names the desktop reads. Anything that is
/// not a list of checks is no checks; `None` for text only JavaScript might read.
fn check_runs(stored: &str) -> Option<Vec<Value>> {
    let Value::Array(stored) = serde_json::from_str(stored).ok()? else {
        return Some(Vec::new());
    };
    stored
        .iter()
        .map(|check| {
            let check = check.as_object()?;
            let or = |key: &str, fallback: Value| match check.get(key) {
                None | Some(Value::Null) => fallback,
                Some(value) => value.clone(),
            };
            Some(json!({
                "name": or("name", json!("")),
                "status": or("status", json!("completed")),
                "conclusion": or("conclusion", Value::Null),
                "detailsUrl": or("url", Value::Null),
                "startedAt": or("startedAt", Value::Null),
                "completedAt": or("completedAt", Value::Null),
            }))
        })
        .collect()
}

/// `git.getPullRequest`: the pull request the runtime last stored for this workspace.
pub async fn get_pull_request(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = super::workspace::input_string(&call, "workspaceId") else {
        return Answer::Original;
    };
    let columns = "pr_number, url, title, state, is_draft, review_decision, head_branch, updated_at, repo_owner, repo_name, checks_json";
    let found = linked(&ctx, id, columns, |r| {
        let text = |i: usize| r.get::<_, String>(i);
        let updated: i64 = r.get(7)?;
        let updated = match updated {
            0 => String::new(),
            ms => crate::js::iso_string(ms),
        };
        Ok(check_runs(&text(10)?).map(|checks| {
            Ok::<_, rusqlite::Error>(json!({
                "number": r.get::<_, i64>(0)?,
                "url": text(1)?,
                "title": text(2)?,
                "body": null,
                "state": text(3)?,
                "isDraft": r.get::<_, i64>(4)? == 1,
                "reviewDecision": r.get::<_, Option<String>>(5)?,
                "mergeable": "unknown",
                "headRefName": text(6)?,
                "updatedAt": updated,
                "checks": checks,
                "repoOwner": text(8)?,
                "repoName": text(9)?,
            }))
        }))
    })
    .await;
    match found {
        Some(Linked::NoWorkspace) => Answer::not_found("Workspace not found", &call.path),
        Some(Linked::NoPullRequest) => Answer::Value(Output::json(Value::Null)),
        Some(Linked::Found(Some(Ok(found)))) => Answer::Value(Output::json(found)),
        _ => Answer::Original,
    }
}

/// The job in a GitHub Actions check's address, `.../actions/runs/<run>/job/<job>`.
fn job_id(details_url: &str) -> Option<&str> {
    let url = reqwest::Url::parse(details_url).ok()?;
    if url.host_str() != Some("github.com") {
        return None;
    }
    static JOB: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"/job/([0-9]+)").ok());
    Some(JOB.as_ref()?.captures(details_url)?.get(1)?.as_str())
}

/// `git.getCheckJobLogs`: one GitHub Actions job's log.
pub async fn get_check_job_logs(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(details_url)) = (
        super::workspace::input_string(&call, "workspaceId"),
        super::workspace::input_string(&call, "detailsUrl"),
    ) else {
        return Answer::Original;
    };
    let found = linked(&ctx, id, "repo_owner, repo_name", |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })
    .await;
    let (owner, repo) = match found {
        Some(Linked::Found(repository)) => repository,
        Some(Linked::NoWorkspace | Linked::NoPullRequest) => {
            return Answer::not_found("Workspace has no associated pull request", &call.path);
        }
        None => return Answer::Original,
    };
    let Some(job) = job_id(&details_url) else {
        let message = "Check is not a GitHub Actions job with downloadable logs";
        let (shape, meta) = procedure_error("BAD_REQUEST", message, &call.path);
        return Answer::Error(shape, meta);
    };
    let Some(job) = job
        .parse()
        .ok()
        .filter(|job| *job <= MAX_SAFE.unsigned_abs())
    else {
        return Answer::Original;
    };
    match super::github::job_logs(&ctx, &owner, &repo, job).await {
        Some(logs) => Answer::Value(Output::json(json!({ "logs": logs }))),
        None => Answer::Original,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> rusqlite::Result<Connection> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "create table workspaces (id text primary key, pull_request_id text);
             create table pull_requests (id text primary key, repo_owner text, repo_name text,
               pr_number integer, url text, title text, state text, is_draft integer,
               head_branch text, review_decision text, checks_status text, merged_at integer,
               updated_at integer);
             create table workspace_pull_requests (workspace_id text, pull_request_id text,
               linked_at integer);
             insert into workspaces values ('w1', 'p2'), ('w2', null);
             insert into pull_requests values
               ('p1', 'acme', 'web', 1, 'u1', 'one', 'odd', 2, 'b1', 'odd', null, null, 10),
               ('p2', 'acme', 'web', 2, 'u2', 'two', 'merged', 1, 'b2', 'approved', 'failure', 5, 11),
               ('p3', 'acme', 'web', 3, 'u3', 'three', 'closed', 0, 'b3', null, 'success', null, 12);
             insert into workspace_pull_requests values ('w1', 'p1', 100), ('w1', 'p2', 50),
               ('w1', 'p3', 200), ('w2', 'p1', 1);",
        )?;
        Ok(conn)
    }

    #[test]
    fn history_reads_rows_as_the_original_maps_them() -> rusqlite::Result<()> {
        let conn = db()?;
        let ids = ["w1".to_owned()];
        let Some(mut rows) = history_rows(&conn, &ids)? else {
            panic!("rows the original reads as they are");
        };
        let mut w1 = rows.remove("w1").unwrap_or_default();
        w1.sort_by(|a, b| {
            b.is_current
                .cmp(&a.is_current)
                .then(b.linked_at.cmp(&a.linked_at))
        });
        let numbers: Vec<_> = w1.iter().map(|e| e.json["number"].clone()).collect();
        assert_eq!(numbers, [json!(2), json!(3), json!(1)]);
        let odd = &w1[2].json;
        assert_eq!(odd["state"], json!("open"));
        assert_eq!(odd["isDraft"], json!(false));
        assert_eq!(odd["reviewDecision"], Value::Null);
        assert_eq!(odd["checksStatus"], json!("none"));
        assert_eq!(w1[0].json["isDraft"], json!(true));
        assert_eq!(w1[0].json["isCurrent"], json!(true));
        conn.execute(
            "update pull_requests set updated_at = 'x' where id = 'p3'",
            [],
        )?;
        assert!(history_rows(&conn, &ids)?.is_none());
        Ok(())
    }

    #[test]
    fn stored_checks_are_renamed_and_filled_in() {
        assert_eq!(
            check_runs(r#"[{"name":"ci","status":"in_progress","url":"u","startedAt":"s"},{}]"#),
            Some(vec![
                json!({ "name": "ci", "status": "in_progress", "conclusion": null,
                    "detailsUrl": "u", "startedAt": "s", "completedAt": null }),
                json!({ "name": "", "status": "completed", "conclusion": null,
                    "detailsUrl": null, "startedAt": null, "completedAt": null }),
            ])
        );
        assert_eq!(check_runs("{}"), Some(vec![]));
        assert_eq!(check_runs("[null]"), None);
        assert_eq!(check_runs("oops"), None);
    }

    #[test]
    fn only_a_github_actions_job_has_logs() {
        let job = |path: &str| job_id(path).map(str::to_owned);
        let url = "https://github.com/a/b/actions/runs/5/job/77?pr=1";
        assert_eq!(job(url).as_deref(), Some("77"));
        assert_eq!(job("https://github.com/a/job/job/8").as_deref(), Some("8"));
        assert_eq!(job("https://github.com/a/b/runs/5"), None);
        assert_eq!(job("https://ci.test/job/5"), None);
        assert_eq!(job("not a url/job/5"), None);
    }

    #[tokio::test]
    async fn the_project_remote_is_preferred_then_origin_then_the_first() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().to_string_lossy().into_owned();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(args)
                .current_dir(&path)
                .output()
        };
        git(&["init", "-q"])?;
        git(&["remote", "add", "zeta", "git@github.com:z/one.git"])?;
        git(&["remote", "add", "plain", "https://example.test/x.git"])?;
        let owner = |repo: Option<GitHubRemote>| repo.map(|r| r.owner);
        assert_eq!(
            owner(github_repo(&path, Some("plain")).await.unwrap_or_default()),
            Some("z".into())
        );
        git(&["remote", "add", "origin", "https://github.com/o/two"])?;
        assert_eq!(
            owner(github_repo(&path, None).await.unwrap_or_default()),
            Some("o".into())
        );
        assert_eq!(
            owner(github_repo(&path, Some("zeta")).await.unwrap_or_default()),
            Some("z".into())
        );
        let missing = dir.path().join("missing").to_string_lossy().into_owned();
        assert_eq!(github_repo(&missing, None).await, Ok(None));
        Ok(())
    }
}
