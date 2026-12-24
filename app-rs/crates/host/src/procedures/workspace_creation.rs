//! `workspaceCreation` reads (trpc/router/workspace-creation): `listProjectWorktrees` and
//! `searchBranches` (wave 3a, second part).

use std::collections::{BTreeMap, HashSet};

use base64::Engine;
use serde_json::{Value, json};

use super::git::git;
use super::{Answer, Ctx, read_db};
use crate::trpc::{Call, Output};

/// One `git worktree list --porcelain` record (`parseWorktreeList`, shared/worktree-list.ts).
#[derive(Debug, Default, PartialEq)]
pub(super) struct Worktree {
    pub(super) path: String,
    pub(super) branch: Option<String>,
    pub(super) bare: bool,
    pub(super) prunable: bool,
}

pub(super) fn parse_worktrees(raw: &str) -> Vec<Worktree> {
    let mut records = Vec::new();
    let mut current: Option<Worktree> = None;
    for line in raw.split('\n') {
        if let Some(path) = line.strip_prefix("worktree ") {
            records.extend(current.take());
            current = Some(Worktree {
                path: path.strip_suffix('\r').unwrap_or(path).to_owned(),
                ..Worktree::default()
            });
            continue;
        }
        let Some(record) = current.as_mut() else {
            continue;
        };
        if let Some(reference) = line.strip_prefix("branch ") {
            let reference = crate::js::trim(reference);
            record.branch = Some(
                reference
                    .strip_prefix("refs/heads/")
                    .unwrap_or(reference)
                    .to_owned(),
            );
        } else if line == "bare" {
            record.bare = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            record.prunable = true;
        } else if line.is_empty() {
            records.extend(current.take());
        }
    }
    records.extend(current);
    records
}

/// `listGitWorktrees`: a failed `git worktree list` reads as no worktrees.
async fn list_worktrees(repo: &str) -> Vec<Worktree> {
    git(repo, &["worktree", "list", "--porcelain"])
        .await
        .map(|raw| parse_worktrees(&raw))
        .unwrap_or_default()
}

/// `normalizeWorktreePath`: the real path, else `path.resolve`.
pub(super) fn normalize(path: &str) -> Option<String> {
    match std::fs::canonicalize(path) {
        Ok(real) => real.to_str().map(str::to_owned),
        Err(_) => crate::node_path::resolve(&[path]),
    }
}

/// The live project's folder, when it is a directory (`requireProjectRepoPath`). `Ok(None)`:
/// no live project.
async fn project_folder(ctx: &Ctx, project_id: String) -> Option<Option<String>> {
    let found: Option<String> = read_db(ctx, move |conn| {
        conn.query_row(
            "select \"repo_path\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
            [&project_id],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    })
    .await?;
    Some(found)
}

fn is_directory(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

/// Live workspaces of a project, in table order: (id, branch, worktree path).
async fn live_workspaces(
    ctx: &Ctx,
    project_id: String,
) -> Option<Vec<(String, Option<String>, String)>> {
    read_db(ctx, move |conn| {
        conn.prepare(
            "select \"id\", \"branch\", \"worktree_path\" from \"workspaces\" where (\"workspaces\".\"project_id\" = ?1 and \"workspaces\".\"archived_at\" is null)",
        )?
        .query_map([&project_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect()
    })
    .await
}

fn input_object(call: &Call) -> Option<serde_json::Map<String, Value>> {
    super::input::plain(call).ok()??.as_object().cloned()
}

pub async fn list_project_worktrees(ctx: Ctx, call: Call) -> Answer {
    let Some(project_id) = input_object(&call).and_then(|i| {
        i.get("projectId")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }) else {
        return Answer::Original;
    };
    let Some(Some(repo)) = project_folder(&ctx, project_id.clone()).await else {
        return Answer::Original;
    };
    if !is_directory(&repo) {
        return Answer::Original;
    }
    let records = list_worktrees(&repo).await;
    let Some(rows) = live_workspaces(&ctx, project_id).await else {
        return Answer::Original;
    };
    let mut by_branch: BTreeMap<String, String> = BTreeMap::new();
    let mut by_path: BTreeMap<String, String> = BTreeMap::new();
    for (id, branch, path) in rows {
        if let Some(branch) = branch.filter(|b| !b.is_empty()) {
            by_branch.insert(branch, id.clone());
        }
        if !path.is_empty() {
            let Some(normalized) = normalize(&path) else {
                return Answer::Original;
            };
            by_path.insert(normalized, id);
        }
    }
    let Some(main) = normalize(&repo) else {
        return Answer::Original;
    };
    let mut worktrees = Vec::new();
    for record in records {
        if record.bare || record.prunable {
            continue;
        }
        let Some(branch) = record.branch.filter(|b| !b.is_empty()) else {
            continue;
        };
        let Some(normalized) = normalize(&record.path) else {
            return Answer::Original;
        };
        let workspace_id = by_path
            .get(&normalized)
            .or_else(|| by_branch.get(&branch))
            .cloned();
        worktrees.push(json!({
            "branch": branch,
            "path": record.path,
            "hasWorkspace": workspace_id.is_some(),
            "workspaceId": workspace_id,
            "isMainWorktree": normalized == main,
        }));
    }
    Answer::Value(Output::json(json!({ "worktrees": worktrees })))
}

/// `searchBranchesInputSchema`, for the inputs the Rust host answers: no `refresh` (its
/// fetch TTL lives in the original), and a cursor and limit that are whole numbers.
struct Search {
    project_id: String,
    query: Option<String>,
    offset: usize,
    limit: usize,
    worktrees_only: bool,
    refresh: bool,
}

fn search_input(call: &Call) -> Option<Search> {
    let input = input_object(call)?;
    let known = ["projectId", "query", "cursor", "limit", "refresh", "filter"];
    if input.keys().any(|k| !known.contains(&k.as_str())) {
        // zod strips unknown keys; the original answers as usual. Kept simple here.
        return None;
    }
    let project_id = input.get("projectId")?.as_str()?.to_owned();
    let query = match input.get("query") {
        None => None,
        Some(Value::String(q)) if q.is_ascii() => Some(q.clone()),
        Some(_) => return None,
    };
    let offset = match input.get("cursor") {
        None => 0,
        Some(Value::String(c)) => decode_cursor(c)?,
        Some(_) => return None,
    };
    let limit = match input.get("limit") {
        None => 50,
        Some(v) => {
            let n = v.as_u64()?;
            if !(1..=200).contains(&n) {
                return None;
            }
            usize::try_from(n).ok()?
        }
    };
    let refresh = match input.get("refresh") {
        None => false,
        Some(Value::Bool(refresh)) => *refresh,
        _ => return None,
    };
    let worktrees_only = match input.get("filter") {
        None => false,
        Some(Value::String(f)) if f == "all" => false,
        Some(Value::String(f)) if f == "worktree" => true,
        Some(_) => return None,
    };
    Some(Search {
        project_id,
        query,
        offset,
        limit,
        worktrees_only,
        refresh,
    })
}

/// `decodeCursor` for a cursor this host would write: base64url of `{"offset":N}` with N a
/// whole number. Anything else (which the original reads leniently) goes to the original.
fn decode_cursor(cursor: &str) -> Option<usize> {
    if cursor.is_empty() {
        return Some(0);
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()?;
    let parsed: Value = serde_json::from_slice(&bytes).ok()?;
    let offset = parsed.get("offset")?.as_u64()?;
    usize::try_from(offset).ok()
}

fn encode_cursor(offset: usize) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{{\"offset\":{offset}}}"))
}

/// `getRecentBranchOrder`: branch name -> ordinal, from `checkout:` reflog entries.
fn recent_branch_order(raw: &str, limit: usize) -> Vec<(String, usize)> {
    let mut order: Vec<(String, usize)> = Vec::new();
    for line in raw.split('\n') {
        // `^checkout: moving from .+ to (.+)$`: the last " to " after at least one character.
        let Some(rest) = line.strip_prefix("checkout: moving from ") else {
            continue;
        };
        // JavaScript's `.` stops at these line terminators.
        if rest.contains(['\r', '\u{2028}', '\u{2029}']) {
            continue;
        }
        let Some(at) = rest.rfind(" to ").filter(|at| *at >= 1) else {
            continue;
        };
        let target = &rest[at + 4..];
        if target.is_empty() {
            continue;
        }
        let name = crate::js::trim(target);
        let hex = name.len() >= 7
            && name.len() <= 40
            && name
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if name.is_empty() || hex {
            continue;
        }
        if !order.iter().any(|(n, _)| n == name) {
            let next = order.len();
            order.push((name.to_owned(), next));
            if order.len() >= limit {
                break;
            }
        }
    }
    order
}

struct Branch {
    name: String,
    last_commit: i64,
    local: bool,
    remote: bool,
}

/// `REMOTE_REFETCH_TTL_MS`: one `git fetch` per project per 30 s.
const REMOTE_REFETCH_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// `shouldRefetchRemote` and `markRefetchRemote` together: true, and marked, when the project's
/// last fetch from here is 30 s old or there was none.
fn should_refetch_remote(project_id: &str) -> bool {
    static LAST: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> =
        std::sync::Mutex::new(None);
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let last = last.get_or_insert_with(Default::default);
    let now = std::time::Instant::now();
    if last
        .get(project_id)
        .is_some_and(|at| now.duration_since(*at) < REMOTE_REFETCH_TTL)
    {
        return false;
    }
    last.insert(project_id.to_owned(), now);
    true
}

pub async fn search_branches(ctx: Ctx, call: Call) -> Answer {
    let Some(search) = search_input(&call) else {
        return Answer::Original;
    };
    // The first page asks for a fetch: the original's own until ORGANON_NEXT_HOST_REST_2.
    if search.refresh && !ctx.next_host_rest_2 {
        return Answer::Original;
    }
    let Some(folder) = project_folder(&ctx, search.project_id.clone()).await else {
        return Answer::Original;
    };
    let Some(repo) = folder else {
        return Answer::Value(Output::json(
            json!({ "defaultBranch": null, "items": [], "nextCursor": null }),
        ));
    };
    if !is_directory(&repo) {
        return Answer::Original;
    }
    if search.refresh {
        if should_refetch_remote(&search.project_id) {
            #[cfg(not(test))]
            let env = crate::git_env::for_repo(&repo).await;
            // Tests fetch from a local remote, without the login shell or the owner's git config.
            #[cfg(test)]
            let env: crate::git_env::Env = std::env::vars()
                .chain([
                    ("GIT_CONFIG_GLOBAL".to_owned(), "/dev/null".to_owned()),
                    ("GIT_CONFIG_NOSYSTEM".to_owned(), "1".to_owned()),
                    ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
                ])
                .collect();
            // Offline: the cached refs are answered.
            let _ =
                super::git_write::run(&env, &repo, &["fetch", "--prune", "--quiet", "--no-tags"])
                    .await;
        }
    }
    // `resolveDefaultBranchName`
    let default_branch = match git(
        &repo,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "--short"],
    )
    .await
    {
        Ok(out) => {
            let trimmed = crate::js::trim(&out);
            trimmed
                .strip_prefix("origin/")
                .unwrap_or(trimmed)
                .to_owned()
        }
        Err(()) => "main".to_owned(),
    };
    // `listWorktreeBranches`: the last path for a branch wins, as in a Map.
    let mut worktree_map: BTreeMap<String, String> = BTreeMap::new();
    for record in list_worktrees(&repo).await {
        let Some(branch) = record.branch.filter(|b| !b.is_empty()) else {
            continue;
        };
        if record.prunable {
            continue;
        }
        worktree_map.insert(branch, record.path);
    }
    let recency = match git(
        &repo,
        &[
            "log",
            "-g",
            "--pretty=%gs",
            "--grep-reflog=checkout:",
            "-n",
            "500",
            "HEAD",
            "--",
        ],
    )
    .await
    {
        Ok(raw) => recent_branch_order(&raw, 30),
        Err(()) => Vec::new(),
    };
    let Some(rows) = live_workspaces(&ctx, search.project_id.clone()).await else {
        return Answer::Original;
    };
    let workspace_branches: HashSet<String> = rows
        .into_iter()
        .filter_map(|(_, branch, _)| branch.filter(|b| !b.is_empty()))
        .collect();

    let mut branches: Vec<Branch> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    if let Ok(raw) = git(
        &repo,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)\t%(refname:short)\t%(committerdate:unix)",
            "refs/heads/",
            "refs/remotes/origin/",
        ],
    )
    .await
    {
        for line in crate::js::trim(&raw).split('\n').filter(|l| !l.is_empty()) {
            let mut fields = line.split('\t');
            let refname = fields.next().unwrap_or_default();
            let _short = fields.next();
            let timestamp = fields.next().unwrap_or("0");
            if refname.is_empty() {
                continue;
            }
            let (name, local) = if let Some(n) = refname.strip_prefix("refs/heads/") {
                (n, true)
            } else if let Some(n) = refname.strip_prefix("refs/remotes/origin/") {
                (n, false)
            } else {
                continue;
            };
            if name.is_empty() || name == "HEAD" {
                continue;
            }
            if let Some(&at) = index.get(name) {
                branches[at].local |= local;
                branches[at].remote |= !local;
                continue;
            }
            // `Number.parseInt(timestamp, 10)`: anything but plain digits is the original's.
            let Ok(last_commit) = timestamp.parse::<i64>() else {
                return Answer::Original;
            };
            index.insert(name.to_owned(), branches.len());
            branches.push(Branch {
                name: name.to_owned(),
                last_commit,
                local,
                remote: !local,
            });
        }
    }

    if search.worktrees_only {
        branches.retain(|b| worktree_map.contains_key(&b.name));
    }
    if let Some(query) = &search.query {
        // `toLowerCase` and Rust's agree on ASCII; other names are the original's.
        if branches.iter().any(|b| !b.name.is_ascii()) {
            return Answer::Original;
        }
        let query = query.to_lowercase();
        branches.retain(|b| b.name.to_lowercase().contains(&query));
    }
    let rank = |name: &str| recency.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
    branches.sort_by(|a, b| {
        let a_default = usize::from(a.name != default_branch);
        let b_default = usize::from(b.name != default_branch);
        a_default
            .cmp(&b_default)
            .then_with(|| match (rank(&a.name), rank(&b.name)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => b.last_commit.cmp(&a.last_commit),
            })
    });
    let total = branches.len();
    let items: Vec<Value> = branches
        .iter()
        .skip(search.offset)
        .take(search.limit)
        .map(|b| {
            json!({
                "name": b.name,
                "lastCommitDate": b.last_commit,
                "isLocal": b.local,
                "isRemote": b.remote,
                "recency": rank(&b.name),
                "worktreePath": worktree_map.get(&b.name),
                "hasWorkspace": workspace_branches.contains(&b.name),
                "isCheckedOut": worktree_map.contains_key(&b.name),
            })
        })
        .collect();
    let next = search
        .offset
        .checked_add(search.limit)
        .filter(|end| *end < total)
        .map(encode_cursor);
    Answer::Value(Output::json(json!({
        "defaultBranch": default_branch,
        "items": items,
        "nextCursor": next,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status();
        assert!(status.is_ok_and(|s| s.success()), "git {args:?}");
    }

    fn names(answer: Answer) -> Option<Vec<String>> {
        let Answer::Value(Output::Value { json, .. }) = answer else {
            return None;
        };
        Some(
            json["items"]
                .as_array()?
                .iter()
                .filter_map(|i| i["name"].as_str().map(str::to_owned))
                .collect(),
        )
    }

    #[tokio::test]
    async fn the_first_page_fetches_once_per_thirty_seconds_with_the_flag() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let remote = dir.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap_or_else(|e| panic!("{e}"));
        sh(&remote, &["init", "-q", "-b", "main"]);
        sh(&remote, &["commit", "-q", "--allow-empty", "-m", "one"]);
        sh(dir.path(), &["clone", "-q", "remote", "repo"]);
        sh(&remote, &["branch", "later"]);
        let repo = dir.path().join("repo").to_string_lossy().into_owned();
        let db = dir.path().join("host.db");
        let conn = rusqlite::Connection::open(&db).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "create table projects (id text primary key, repo_path text, deleted_at integer);
             create table workspaces (id text, project_id text, branch text, worktree_path text, archived_at integer);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        conn.execute(
            "insert into projects (id, repo_path) values ('fetch-p1', ?1)",
            [&repo],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let db = db.to_string_lossy().into_owned();
        let call = |refresh: bool| Call {
            path: "workspaceCreation.searchBranches".into(),
            input: Some(json!({ "json": { "projectId": "fetch-p1", "refresh": refresh } })),
        };
        let off = super::super::tests::ctx(&[("HOST_DB_PATH", db.as_str())]);
        assert!(matches!(
            search_branches(off.clone(), call(true)).await,
            Answer::Original
        ));
        assert_eq!(
            names(search_branches(off, call(false)).await),
            Some(vec!["main".to_owned()])
        );

        let on = super::super::tests::ctx(&[
            ("HOST_DB_PATH", db.as_str()),
            ("ORGANON_NEXT_HOST_REST_2", "1"),
        ]);
        let mut fetched = names(search_branches(on.clone(), call(true)).await).unwrap_or_default();
        fetched.sort();
        assert_eq!(fetched, ["later", "main"]);
        // Inside the 30 s the first page reads the refs as they are.
        sh(&remote, &["branch", "latest"]);
        let mut again = names(search_branches(on, call(true)).await).unwrap_or_default();
        again.sort();
        assert_eq!(again, ["later", "main"]);
    }

    #[tokio::test]
    async fn a_fetch_that_fails_answers_the_cached_refs() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let remote = dir.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap_or_else(|e| panic!("{e}"));
        sh(&remote, &["init", "-q", "-b", "main"]);
        sh(&remote, &["commit", "-q", "--allow-empty", "-m", "one"]);
        sh(dir.path(), &["clone", "-q", "remote", "repo"]);
        let repo = dir.path().join("repo");
        // The remote gone: what an offline fetch meets.
        sh(
            &repo,
            &[
                "remote",
                "set-url",
                "origin",
                "/nonexistent/organon-test-remote",
            ],
        );
        let repo = repo.to_string_lossy().into_owned();
        let db = dir.path().join("host.db");
        let conn = rusqlite::Connection::open(&db).unwrap_or_else(|e| panic!("{e}"));
        conn.execute_batch(
            "create table projects (id text primary key, repo_path text, deleted_at integer);
             create table workspaces (id text, project_id text, branch text, worktree_path text, archived_at integer);",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        conn.execute(
            "insert into projects (id, repo_path) values ('fetch-offline', ?1)",
            [&repo],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let db = db.to_string_lossy().into_owned();
        let on = super::super::tests::ctx(&[
            ("HOST_DB_PATH", db.as_str()),
            ("ORGANON_NEXT_HOST_REST_2", "1"),
        ]);
        let call = Call {
            path: "workspaceCreation.searchBranches".into(),
            input: Some(json!({ "json": { "projectId": "fetch-offline", "refresh": true } })),
        };
        assert_eq!(
            names(search_branches(on, call).await),
            Some(vec!["main".to_owned()])
        );
        // A missing project with the flag off stays the original's, as before 6-5h.
        let off = super::super::tests::ctx(&[("HOST_DB_PATH", db.as_str())]);
        let missing = Call {
            path: "workspaceCreation.searchBranches".into(),
            input: Some(json!({ "json": { "projectId": "missing", "refresh": true } })),
        };
        assert!(matches!(
            search_branches(off, missing).await,
            Answer::Original
        ));
    }

    #[test]
    fn worktree_list_follows_parse_worktree_list() {
        let raw = "worktree /a\nHEAD 1\nbranch refs/heads/main\n\nworktree /b\nHEAD 2\ndetached\n\nworktree /c\nbare\n\nworktree /d\nHEAD 3\nbranch refs/heads/gone\nprunable gitdir file points to non-existent location\n\nworktree /e\r\nbranch odd\n";
        let records = parse_worktrees(raw);
        assert_eq!(records.len(), 5);
        assert_eq!(records[0].branch.as_deref(), Some("main"));
        assert_eq!(records[1].branch, None);
        assert!(records[2].bare);
        assert!(records[3].prunable);
        assert_eq!(records[4].path, "/e");
        assert_eq!(records[4].branch.as_deref(), Some("odd"));
    }

    #[test]
    fn cursors_round_trip_as_the_original_writes_them() {
        assert_eq!(encode_cursor(1), "eyJvZmZzZXQiOjF9");
        assert_eq!(decode_cursor("eyJvZmZzZXQiOjF9"), Some(1));
        assert_eq!(decode_cursor(""), Some(0));
        assert_eq!(decode_cursor("!!"), None);
    }

    #[test]
    fn recency_reads_checkout_reflog_entries() {
        let raw = "checkout: moving from main to feature\ncommit: x\ncheckout: moving from feature to main\ncheckout: moving from a to b to c\ncheckout: moving from main to 0123abcd\ncheckout: moving from x to feature\n";
        assert_eq!(
            recent_branch_order(raw, 30),
            vec![
                ("feature".to_owned(), 0),
                ("main".to_owned(), 1),
                ("c".to_owned(), 2)
            ]
        );
        assert_eq!(recent_branch_order(raw, 1), vec![("feature".to_owned(), 0)]);
    }
}
