//! `git` reads (trpc/router/git/git.ts) and `workspace.gitStatus`: `listBranches`,
//! `getBaseBranch`, `listCommits`, `getCommitFiles`.
//!
//! git runs as host-service runs it: the same arguments, `LC_ALL=C` and `GIT_OPTIONAL_LOCKS=0`
//! (runtime/git/git.ts), output read as UTF-8. Where host-service swallows a git failure
//! (`catch {}`), so does this; where it lets one escape, the call goes to the original.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::workspace::{find_workspace, input_string, text};
use super::{Answer, Ctx, read_db};
use crate::js;
use crate::trpc::{Call, Output};

/// Runs `git <args>` in `cwd`; `Err` for a failed spawn or a non-zero exit, as simple-git rejects.
pub(super) async fn git(cwd: &str, args: &[&str]) -> Result<String, ()> {
    let output = crate::git_binary::command()
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| ())?;
    if !output.status.success() {
        return Err(());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `resolveGitWorktreePath` (git/utils/resolve-worktree.ts) for the case it returns a path:
/// the workspace exists, its worktree is a readable directory, and it is a git workspace (a
/// branch, or a `.git` entry `existsSync` sees, D-77). Anything else is the original's error.
pub(super) async fn worktree(ctx: &Ctx, call: &Call, key: &str) -> Option<String> {
    worktree_of(ctx, input_string(call, key)?).await
}

pub(super) async fn worktree_of(ctx: &Ctx, id: String) -> Option<String> {
    let row = read_db(ctx, move |conn| find_workspace(conn, &id)).await??;
    let path = text(&row, "worktreePath")
        .filter(|p| !p.is_empty())?
        .to_owned();
    let readable = std::fs::metadata(&path).ok()?.is_dir() && std::fs::read_dir(&path).is_ok();
    let plain_folder = row.get("branch").is_none_or(Value::is_null)
        && std::fs::metadata(format!("{path}/.git")).is_err();
    (readable && !plain_folder).then_some(path)
}

/// `resolveGitWorktreePath` whole, with the errors it throws (6-5b, `ORGANON_NEXT_HOST_REST=1`):
/// `Ok` for a folder git runs in, `Err(Some)` for Node's refusal, `Err(None)` for the original,
/// which lets git fail on a path that is a file and words a database error its own way.
pub(super) async fn git_worktree(
    ctx: &Ctx,
    id: String,
    path: &str,
) -> Result<String, Option<Answer>> {
    let refuse = |code: &str, message: &str| {
        let (shape, meta) = crate::trpc::procedure_error(code, message, path);
        Err(Some(Answer::Error(shape, meta)))
    };
    let Some(row) = read_db(ctx, move |conn| find_workspace(conn, &id))
        .await
        .ok_or(None)?
    else {
        return refuse("NOT_FOUND", "Workspace not found");
    };
    let Some(worktree) = text(&row, "worktreePath").filter(|p| !p.is_empty()) else {
        return refuse("NOT_FOUND", "Workspace not found");
    };
    match crate::terminal::path_state(std::path::Path::new(worktree)) {
        "inaccessible" => {
            return refuse("FORBIDDEN", &super::git_write::inaccessible(Some(worktree)));
        }
        "missing" => return refuse("NOT_FOUND", "Worktree no longer exists on disk"),
        "file" => return Err(None),
        _ => {}
    }
    if row.get("branch").is_none_or(Value::is_null)
        && std::fs::metadata(format!("{worktree}/.git")).is_err()
    {
        return refuse(
            "PRECONDITION_FAILED",
            "This folder is not a git repository.",
        );
    }
    Ok(worktree.to_owned())
}

/// zod 4's refusal of an input `z.object` of `fields` reads, as tRPC answers it: `BAD_REQUEST`
/// whose message is `JSON.stringify(issues, null, 2)`. `None` for input superjson meta makes
/// the original's to read, and for input zod takes.
pub(super) fn zod_refusal(call: &Call, fields: &[(&str, Field)]) -> Option<Answer> {
    let received = |value: Option<&Value>| match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    };
    let invalid_type = |expected: &str, path: Vec<&str>, value: Option<&Value>| {
        json!({
            "expected": expected,
            "code": "invalid_type",
            "path": path,
            "message": format!("Invalid input: expected {expected}, received {}", received(value)),
        })
    };
    let input = super::input::plain(call).ok()?;
    let mut issues = Vec::new();
    match &input {
        Some(Value::Object(object)) => {
            for (name, field) in fields {
                let value = object.get(*name);
                match field {
                    Field::String if !matches!(value, Some(Value::String(_))) => {
                        issues.push(invalid_type("string", vec![*name], value));
                    }
                    Field::OptionalString if !matches!(value, None | Some(Value::String(_))) => {
                        issues.push(invalid_type("string", vec![*name], value));
                    }
                    Field::OptionalEnum(values)
                        if value
                            .is_some_and(|v| !v.as_str().is_some_and(|v| values.contains(&v))) =>
                    {
                        let options: Vec<String> =
                            values.iter().map(|v| format!("\"{v}\"")).collect();
                        issues.push(json!({
                            "code": "invalid_value",
                            "values": values,
                            "path": [name],
                            "message": format!("Invalid option: expected one of {}", options.join("|")),
                        }));
                    }
                    _ => {}
                }
            }
        }
        other => issues.push(invalid_type("object", vec![], other.as_ref())),
    }
    if issues.is_empty() {
        return None;
    }
    let message = serde_json::to_string_pretty(&issues).ok()?;
    let (shape, meta) = crate::trpc::procedure_error("BAD_REQUEST", &message, &call.path);
    Some(Answer::Error(shape, meta))
}

/// A field of an input object, as `zod_refusal` checks it.
pub(super) enum Field {
    String,
    OptionalString,
    OptionalEnum(&'static [&'static str]),
}

/// An optional string input: `Ok(None)` when absent, `Err` for any other type.
pub(super) fn optional_string(call: &Call, key: &str) -> Result<Option<String>, ()> {
    match super::input::plain(call)?.as_ref().and_then(|i| i.get(key)) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

/// simple-git 4's `status()`: `git status --porcelain -b -u --null`, parsed as its
/// `StatusSummary` parser does, keeping what `workspace.gitStatus` returns.
pub(crate) struct Status {
    pub current: Option<String>,
    pub files: Vec<StatusFile>,
}

/// simple-git's `FileStatusSummary`; `from` is set for a rename only.
pub(crate) struct StatusFile {
    pub path: String,
    pub index: String,
    pub working: String,
    pub from: Option<String>,
}

/// `/^(.+)\0(.+)$/` on a rename's path: `.` stops at a line terminator, so a name holding
/// one leaves both sides the whole text, as simple-git's fallback `[null, path, path]` does.
fn split_rename(path: &str) -> (String, String) {
    let terminators = ['\n', '\r', '\u{2028}', '\u{2029}'];
    match path.rsplit_once('\0') {
        Some((to, from)) if !to.is_empty() && !from.is_empty() && !path.contains(terminators) => {
            (to.to_owned(), from.to_owned())
        }
        _ => (path.to_owned(), path.to_owned()),
    }
}

pub(crate) fn parse_status(raw: &str) -> Status {
    static CURRENT: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^(.+?)(?:\.{3}|\s|$)").ok());
    static ON: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\son\s(\S+?)(?:\.{3}|$)").ok());
    let mut status = Status {
        current: None,
        files: Vec::new(),
    };
    let records: Vec<&str> = raw.split('\0').collect();
    let mut i = 0;
    while i < records.len() {
        let mut record = js::trim(records[i]).to_owned();
        i += 1;
        if record.is_empty() {
            continue;
        }
        if record.starts_with('R') {
            record.push('\0');
            record.push_str(records.get(i).copied().unwrap_or_default());
            i += 1;
        }
        let line = js::trim(&record);
        let chars: Vec<char> = line.chars().collect();
        let (index, working, path) = if chars.get(2) == Some(&' ') {
            (chars[0], chars[1], chars.iter().skip(3).collect::<String>())
        } else if chars.get(1) == Some(&' ') {
            (' ', chars[0], chars.iter().skip(2).collect::<String>())
        } else {
            continue;
        };
        let code = format!("{index}{working}");
        if code == "##" {
            let pick = |re: &Option<regex::Regex>| {
                re.as_ref()
                    .and_then(|re| re.captures(&path))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_owned())
                    .filter(|s| !s.is_empty())
            };
            status.current = pick(&CURRENT);
            if let Some(on) = pick(&ON) {
                status.current = Some(on);
            }
            continue;
        }
        if code == "!!" {
            continue;
        }
        let (path, from) = if index == 'R' || working == 'R' {
            let (to, from) = split_rename(&path);
            (to, Some(from))
        } else {
            (path, None)
        };
        status.files.push(StatusFile {
            path,
            index: index.to_string(),
            working: working.to_string(),
            from,
        });
    }
    status
}

pub async fn workspace_git_status(ctx: Ctx, call: Call) -> Answer {
    let Some(path) = worktree(&ctx, &call, "id").await else {
        return Answer::Original;
    };
    let Ok(raw) = git(&path, &["status", "--porcelain", "-b", "-u", "--null"]).await else {
        return Answer::Original;
    };
    let status = parse_status(&raw);
    let clean = status.files.is_empty();
    let files: Vec<Value> = status
        .files
        .into_iter()
        .map(|f| json!({ "path": f.path, "index": f.index, "workingDir": f.working }))
        .collect();
    Answer::Value(Output::json(json!({
        "workspaceId": input_string(&call, "id"),
        "branch": status.current,
        "files": files,
        "isClean": clean,
    })))
}

pub async fn list_branches(ctx: Ctx, call: Call) -> Answer {
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let raw = git(
        &path,
        &[
            "for-each-ref",
            "refs/heads/",
            "--format=%(HEAD)\t%(refname:short)",
        ],
    )
    .await
    .unwrap_or_default();
    let branches: Vec<Value> = js::trim(&raw)
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| match line.split_once('\t') {
            None => json!({ "name": line, "isHead": false }),
            Some((head, name)) => json!({ "isHead": head == "*", "name": name }),
        })
        .collect();
    Answer::Value(Output::json(json!({ "branches": branches })))
}

pub async fn get_base_branch(ctx: Ctx, call: Call) -> Answer {
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let current = git(&path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .unwrap_or_default();
    let current = js::trim(&current);
    if current.is_empty() || current == "HEAD" {
        return Answer::Value(Output::json(json!({ "baseBranch": null })));
    }
    let configured = git(&path, &["config", &format!("branch.{current}.base")])
        .await
        .unwrap_or_default();
    let configured = js::trim(&configured);
    Answer::Value(Output::json(json!({
        "baseBranch": (!configured.is_empty()).then_some(configured),
    })))
}

/// `resolveBaseComparison`'s answer (git-helpers.ts). The default is what its callers use when
/// there is none: compare with `HEAD`.
pub(super) struct Base {
    pub branch: Option<String>,
    pub base_ref: String,
    /// The remote and branch that keep `base_ref` current; none for a local one.
    pub fetch: Option<(String, String)>,
}

impl Default for Base {
    fn default() -> Self {
        Self {
            branch: None,
            base_ref: "HEAD".into(),
            fetch: None,
        }
    }
}

async fn base_ref(cwd: &str, explicit: Option<String>) -> String {
    let base = base_comparison(cwd, explicit).await;
    base.unwrap_or_default().base_ref
}

/// `resolveBaseComparison` (git-helpers.ts). `""` as the explicit branch, or an empty
/// `origin/HEAD`, stops the search like JavaScript's `??` does.
pub(super) async fn base_comparison(cwd: &str, explicit: Option<String>) -> Option<Base> {
    let branch = match explicit {
        Some(branch) => branch,
        None => match git(
            cwd,
            &["symbolic-ref", "refs/remotes/origin/HEAD", "--short"],
        )
        .await
        {
            Ok(out) => js::trim(&out)
                .strip_prefix("origin/")
                .unwrap_or(js::trim(&out))
                .to_owned(),
            Err(()) => {
                let mut found = None;
                for candidate in ["main", "master"] {
                    let reference = format!("refs/remotes/origin/{candidate}");
                    let exists = git(cwd, &["rev-parse", "--verify", "--quiet", &reference])
                        .await
                        .is_ok_and(|out| !js::trim(&out).is_empty());
                    if exists {
                        found = Some(candidate.to_owned());
                        break;
                    }
                }
                found?
            }
        },
    };
    if branch.is_empty() {
        return None;
    }
    // Both reads at once, as resolveUpstream's Promise.all runs them.
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");
    let remote_args = ["config", "--get", remote_key.as_str()];
    let merge_args = ["config", "--get", merge_key.as_str()];
    let (remote, merge) = tokio::join!(git(cwd, &remote_args), git(cwd, &merge_args));
    if let (Ok(remote), Ok(merge)) = (remote, merge) {
        let merge = js::trim(&merge);
        let remote_branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
        let remote = js::trim(&remote);
        if !remote.is_empty() && !remote_branch.is_empty() {
            let local = remote == ".";
            return Some(Base {
                base_ref: if local {
                    remote_branch.to_owned()
                } else {
                    format!("{remote}/{remote_branch}")
                },
                fetch: (!local).then(|| (remote.to_owned(), remote_branch.to_owned())),
                branch: Some(branch),
            });
        }
    }
    Some(Base {
        base_ref: format!("origin/{branch}"),
        fetch: Some(("origin".into(), branch.clone())),
        branch: Some(branch),
    })
}

pub async fn list_commits(ctx: Ctx, call: Call) -> Answer {
    let Ok(explicit) = optional_string(&call, "baseBranch") else {
        return Answer::Original;
    };
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let base = base_ref(&path, explicit).await;
    let range = format!("{base}..HEAD");
    let raw = git(
        &path,
        &["log", &range, "--format=%H\t%h\t%s\t%an\t%ae\t%aI"],
    )
    .await
    .unwrap_or_default();
    let commits: Vec<Value> = js::trim(&raw)
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let field = |i: usize| fields.get(i).copied().unwrap_or_default();
            json!({
                "hash": field(0),
                "shortHash": field(1),
                "message": field(2),
                "author": field(3),
                "authorEmail": field(4),
                "date": field(5),
            })
        })
        .collect();
    Answer::Value(Output::json(json!({ "commits": commits })))
}

/// `mapGitStatus` (git-helpers.ts).
pub(super) fn file_status(code: &str) -> &'static str {
    match code {
        "A" => "added",
        "D" => "deleted",
        "R" => "renamed",
        "C" => "copied",
        "T" => "changed",
        "?" => "untracked",
        _ => "modified",
    }
}

pub(super) struct Numstat {
    additions: i64,
    deletions: i64,
    binary: bool,
}

/// `ChangedFile` (trpc/router/git/types.ts).
#[derive(Clone)]
pub(super) struct ChangedFile {
    pub path: String,
    /// `None` is a field left out, `Some(None)` one set to `undefined`, which superjson keeps.
    old_path: Option<Option<String>>,
    pub status: &'static str,
    pub additions: Option<i64>,
    pub deletions: Option<i64>,
    /// `None` is a field left out.
    pub binary: Option<bool>,
}

impl ChangedFile {
    /// A file of a diff; one its numstat does not name has no changed lines.
    pub fn new(
        stats: Option<&Numstat>,
        path: String,
        old_path: Option<String>,
        status: &'static str,
    ) -> Self {
        Self {
            path,
            old_path: Some(old_path),
            status,
            additions: Some(stats.map_or(0, |s| s.additions)),
            deletions: Some(stats.map_or(0, |s| s.deletions)),
            binary: Some(stats.is_some_and(|s| s.binary)),
        }
    }

    pub fn untracked(path: String) -> Self {
        Self {
            path,
            old_path: None,
            status: "untracked",
            additions: None,
            deletions: None,
            binary: None,
        }
    }

    pub fn old_path(&self) -> Option<&str> {
        self.old_path.as_ref()?.as_deref()
    }
}

/// The files as the answer's field `name` holds them.
pub(super) fn files_json(
    name: &str,
    files: &[ChangedFile],
    meta: &mut BTreeMap<String, Value>,
) -> Value {
    let rows = files.iter().enumerate().map(|(at, file)| {
        let mut row = json!({
            "path": file.path,
            "status": file.status,
            "additions": file.additions,
            "deletions": file.deletions,
        });
        if let Some(old) = &file.old_path {
            row["oldPath"] = json!(old);
            if old.is_none() {
                meta.insert(format!("{name}.{at}.oldPath"), json!(["undefined"]));
            }
        }
        if let Some(binary) = file.binary {
            row["isBinary"] = json!(binary);
        }
        row
    });
    Value::Array(rows.collect())
}

/// `Number.parseInt(s, 10)` for git's numbers: leading digits, or 0 when there are none
/// (JavaScript would give NaN, which git never prints here).
fn parse_int(s: &str) -> i64 {
    let digits: String = s
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// `parseNumstat` (git-helpers.ts).
pub(super) fn parse_numstat(raw: &str) -> HashMap<String, Numstat> {
    let mut out = HashMap::new();
    let entries: Vec<&str> = raw.split('\0').collect();
    let mut i = 0;
    while i < entries.len() {
        let entry = entries[i];
        i += 1;
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let stats = || Numstat {
            additions: if add == "-" {
                0
            } else {
                parse_int(if add.is_empty() { "0" } else { add })
            },
            deletions: if del == "-" {
                0
            } else {
                parse_int(if del.is_empty() { "0" } else { del })
            },
            binary: add == "-" && del == "-",
        };
        if path.is_empty() {
            let old = entries.get(i).copied().unwrap_or_default();
            let new = entries.get(i + 1).copied().unwrap_or_default();
            i += 2;
            if !new.is_empty() {
                out.insert(new.to_owned(), stats());
            }
            if !old.is_empty() {
                out.insert(old.to_owned(), stats());
            }
        } else {
            out.insert(path.to_owned(), stats());
        }
    }
    out
}

/// `parseNameStatus` (git-helpers.ts): (status, path, oldPath).
pub(super) fn parse_name_status(raw: &str) -> Vec<(String, String, Option<String>)> {
    let fields: Vec<&str> = raw.split('\0').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        let head = fields[i];
        i += 1;
        if head.is_empty() {
            continue;
        }
        let code: String = head.chars().next().map_or("?".into(), |c| c.to_string());
        let take = |i: usize| fields.get(i).copied().unwrap_or_default().to_owned();
        if code == "R" || code == "C" {
            out.push((code, take(i + 1), Some(take(i))));
            i += 2;
        } else {
            out.push((code, take(i), None));
            i += 1;
        }
    }
    out
}

pub async fn get_commit_files(ctx: Ctx, call: Call) -> Answer {
    let Some(commit) = input_string(&call, "commitHash") else {
        return Answer::Original;
    };
    let Ok(from) = optional_string(&call, "fromHash") else {
        return Answer::Original;
    };
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let from = from
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| format!("{commit}^"));
    let name_status = [
        "diff",
        "--name-status",
        "-z",
        from.as_str(),
        commit.as_str(),
    ];
    let numstat = ["diff", "--numstat", "-z", from.as_str(), commit.as_str()];
    let (names, numbers) = tokio::join!(git(&path, &name_status), git(&path, &numstat));
    let mut files = Vec::new();
    let mut meta = BTreeMap::new();
    if let (Ok(names), Ok(numbers)) = (names, numbers) {
        let numstat = parse_numstat(&numbers);
        for (status, file, old) in parse_name_status(&names) {
            if !file.is_empty() {
                let stats = numstat.get(&file);
                files.push(ChangedFile::new(stats, file, old, file_status(&status)));
            }
        }
    }
    let json = json!({ "files": files_json("files", &files, &mut meta) });
    Answer::Value(Output::Value { json, meta })
}

/// `getDefaultBranchName` (git-helpers.ts): `origin/HEAD`'s branch, `None` when unset.
async fn default_branch(cwd: &str) -> Option<String> {
    let out = git(
        cwd,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "--short"],
    )
    .await
    .ok()?;
    let out = js::trim(&out);
    Some(out.strip_prefix("origin/").unwrap_or(out).to_owned())
}

pub async fn get_branch_sync_status(ctx: Ctx, call: Call) -> Answer {
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let current = git(&path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .unwrap_or_default();
    let current = js::trim(&current).to_owned();
    let detached = current.is_empty() || current == "HEAD";
    let default = default_branch(&path).await;
    let is_default = !detached
        && default
            .as_deref()
            .is_some_and(|d| !d.is_empty() && d == current);
    // simple-git's `getRemotes(false)`: the names `git remote` prints, one per line.
    let has_repo = git(&path, &["remote"])
        .await
        .is_ok_and(|out| out.lines().any(|line| !js::trim(line).is_empty()));
    let (mut has_upstream, mut push, mut pull) = (false, 0i64, 0i64);
    if git(&path, &["rev-parse", "--abbrev-ref", "@{upstream}"])
        .await
        .is_ok()
    {
        has_upstream = true;
        if let Ok(tracking) = git(
            &path,
            &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
        )
        .await
        {
            let mut counts = js::trim(&tracking).split_whitespace();
            pull = parse_int(counts.next().unwrap_or("0"));
            push = parse_int(counts.next().unwrap_or("0"));
        }
    }
    let uncommitted = git(&path, &["status", "--porcelain", "-b", "-u", "--null"])
        .await
        .is_ok_and(|raw| !parse_status(&raw).files.is_empty());
    Answer::Value(Output::json(json!({
        "hasRepo": has_repo,
        "hasUpstream": has_upstream,
        "pushCount": push,
        "pullCount": pull,
        "isDefaultBranch": is_default,
        "isDetached": detached,
        "hasUncommitted": uncommitted,
        "currentBranch": if detached { Value::Null } else { json!(current) },
        "defaultBranch": default,
    })))
}

/// `assertSafeRelativePath` (git-helpers.ts): relative, no `..`, not the root.
pub(super) fn safe_relative_path(path: &str) -> bool {
    if crate::node_path::is_absolute(path) {
        return false;
    }
    let normalized = crate::node_path::normalize(path);
    !(normalized.split('/').any(|part| part == "..") || normalized.is_empty() || normalized == ".")
}

/// `git show <spec>`, or `""` when it fails, as `loadFileDiffContent` reads each side.
async fn show(cwd: &str, spec: String) -> String {
    git(cwd, &["show", &spec]).await.unwrap_or_default()
}

/// The category and refs every diff read shares (`getDiffInputShape`, `resolveDiffCategoryRefs`).
struct DiffQuery {
    category: String,
    base: Option<String>,
    commit: Option<String>,
    from: Option<String>,
}

impl DiffQuery {
    /// The checks host-service makes before reading; `None` hands the call to the original.
    fn parse(call: &Call) -> Option<Self> {
        let category = input_string(call, "category")?;
        let (Ok(base), Ok(commit), Ok(from)) = (
            optional_string(call, "baseBranch"),
            optional_string(call, "commitHash"),
            optional_string(call, "fromHash"),
        ) else {
            return None;
        };
        let known = matches!(
            category.as_str(),
            "against-base" | "staged" | "unstaged" | "commit"
        );
        if !known || (category == "commit" && commit.is_none()) {
            return None;
        }
        Some(Self {
            category,
            base,
            commit,
            from,
        })
    }
}

/// The refs `resolveDiffCategoryRefs` picks: (old side, new side) for against-base and commit.
#[derive(Clone)]
enum Refs {
    AgainstBase { origin: String },
    Commit { from: String, to: String },
    Index,
}

async fn diff_refs(root: &str, query: DiffQuery) -> Refs {
    match query.category.as_str() {
        "against-base" => {
            let base = base_ref(root, query.base).await;
            let origin = match git(root, &["merge-base", &base, "HEAD"]).await {
                Ok(out) => js::trim(&out).to_owned(),
                Err(()) => base,
            };
            Refs::AgainstBase { origin }
        }
        "commit" => {
            let to = query.commit.unwrap_or_default();
            // `??`: an empty fromHash is kept, unlike getCommitFiles' `||`.
            let from = query.from.unwrap_or_else(|| format!("{to}^"));
            Refs::Commit { from, to }
        }
        _ => Refs::Index,
    }
}

/// `loadFileDiffContent` (git-helpers.ts).
async fn load_file_diff(root: &str, category: &str, refs: &Refs, file: &str) -> Value {
    let (old, new) = match (category, refs) {
        ("against-base", Refs::AgainstBase { origin }) => (
            show(root, format!("{origin}:{file}")).await,
            show(root, format!("HEAD:{file}")).await,
        ),
        ("commit", Refs::Commit { from, to }) => (
            show(root, format!("{from}:{file}")).await,
            show(root, format!("{to}:{file}")).await,
        ),
        ("staged", _) => (
            show(root, format!("HEAD:{file}")).await,
            show(root, format!(":0:{file}")).await,
        ),
        _ => {
            let on_disk = std::fs::read(format!("{root}/{file}"))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            (show(root, format!(":0:{file}")).await, on_disk)
        }
    };
    let name = file.rsplit('/').next().unwrap_or(file);
    json!({
        "oldFile": { "name": name, "contents": old },
        "newFile": { "name": name, "contents": new },
    })
}

pub async fn get_diff(ctx: Ctx, call: Call) -> Answer {
    let (Some(file), Some(query)) = (input_string(&call, "path"), DiffQuery::parse(&call)) else {
        return Answer::Original;
    };
    if !safe_relative_path(&file) {
        return Answer::Original;
    }
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let category = query.category.clone();
    let refs = diff_refs(&root, query).await;
    Answer::Value(Output::json(
        load_file_diff(&root, &category, &refs, &file).await,
    ))
}

/// A string array input of at most `max` items, all safe relative paths; `Err` otherwise.
fn path_list(call: &Call, key: &str, min: usize, max: usize) -> Result<Option<Vec<String>>, ()> {
    let input = super::input::plain(call)?;
    let Some(value) = input.as_ref().and_then(|i| i.get(key)) else {
        return if min == 0 { Ok(None) } else { Err(()) };
    };
    let items = value.as_array().ok_or(())?;
    if items.len() < min || items.len() > max {
        return Err(());
    }
    let paths: Vec<String> = items
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or(()))
        .collect::<Result<_, _>>()?;
    if paths.iter().all(|p| safe_relative_path(p)) {
        Ok(Some(paths))
    } else {
        Err(())
    }
}

/// `MAX_DIFF_BULK_PATHS` (git.ts).
const MAX_DIFF_BULK_PATHS: usize = 2000;
/// `DIFF_BULK_CONCURRENCY` (workers/tasks/git.ts).
const DIFF_BULK_CONCURRENCY: usize = 8;

pub async fn get_diff_bulk(ctx: Ctx, call: Call) -> Answer {
    let (Ok(Some(paths)), Some(query)) = (
        path_list(&call, "paths", 1, MAX_DIFF_BULK_PATHS),
        DiffQuery::parse(&call),
    ) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let category = query.category.clone();
    let refs = diff_refs(&root, query).await;
    use futures_util::StreamExt;
    let diffs: Vec<Value> = futures_util::stream::iter(paths)
        .map(|file| {
            let (root, category, refs) = (root.clone(), category.clone(), refs.clone());
            async move {
                let mut diff = load_file_diff(&root, &category, &refs, &file).await;
                let mut entry = serde_json::Map::new();
                entry.insert("path".into(), json!(file));
                if let Value::Object(sides) = diff.take() {
                    entry.extend(sides);
                }
                Value::Object(entry)
            }
        })
        .buffered(DIFF_BULK_CONCURRENCY)
        .collect()
        .await;
    Answer::Value(Output::json(json!({ "diffs": diffs })))
}

/// `DIFF_SIDE_FILE_MAX_BYTES` (git.ts).
const DIFF_SIDE_FILE_MAX_BYTES: u64 = 10 * 1024 * 1024;

pub async fn read_diff_side_file(ctx: Ctx, call: Call) -> Answer {
    let (Some(file), Some(side), Some(query)) = (
        input_string(&call, "path"),
        input_string(&call, "side"),
        DiffQuery::parse(&call),
    ) else {
        return Answer::Original;
    };
    let Ok(input) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let max_bytes = match input.as_ref().and_then(|i| i.get("maxBytes")) {
        None => DIFF_SIDE_FILE_MAX_BYTES,
        Some(v) => match v.as_u64() {
            Some(n) if (1..=DIFF_SIDE_FILE_MAX_BYTES).contains(&n) => n,
            _ => return Answer::Original,
        },
    };
    let side_ok = side == "old" || side == "new";
    if !side_ok || !safe_relative_path(&file) || (query.category == "unstaged" && side == "new") {
        return Answer::Original;
    }
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let category = query.category.clone();
    let refs = diff_refs(&root, query).await;
    // `diffSideObjectSpec` (diff-side-blob.ts).
    let spec = match (category.as_str(), side.as_str(), &refs) {
        ("against-base", "old", Refs::AgainstBase { origin }) => format!("{origin}:{file}"),
        ("against-base", _, _) => format!("HEAD:{file}"),
        ("commit", "old", Refs::Commit { from, .. }) => format!("{from}:{file}"),
        ("commit", _, Refs::Commit { to, .. }) => format!("{to}:{file}"),
        ("staged", "old", _) => format!("HEAD:{file}"),
        ("staged", _, _) => format!(":0:{file}"),
        _ => format!(":0:{file}"),
    };
    let missing = || Answer::Value(Output::json(json!({ "kind": "missing" })));
    // `readDiffSideBlob`: resolve the object, check its size, then read it as bytes.
    let Ok(oid) = git(&root, &["rev-parse", "--verify", "--quiet", &spec]).await else {
        return missing();
    };
    let oid = js::trim(&oid).to_owned();
    if oid.is_empty() {
        return missing();
    }
    let Ok(size) = git(&root, &["cat-file", "-s", &oid]).await else {
        return Answer::Original;
    };
    let Ok(size) = js::trim(&size).parse::<u64>() else {
        return Answer::Original;
    };
    if size > max_bytes {
        return Answer::Value(Output::json(json!({
            "kind": "bytes", "content": null, "byteLength": size, "exceededLimit": true,
        })));
    }
    let Ok(bytes) = git_bytes(&root, &["cat-file", "-p", &oid]).await else {
        return Answer::Original;
    };
    use base64::Engine;
    Answer::Value(Output::json(json!({
        "kind": "bytes",
        "content": base64::engine::general_purpose::STANDARD.encode(&bytes),
        "byteLength": bytes.len(),
        "exceededLimit": false,
    })))
}

/// `git <args>` with its output as bytes (simple-git's `binaryCatFile`).
async fn git_bytes(cwd: &str, args: &[&str]) -> Result<Vec<u8>, ()> {
    let output = crate::git_binary::command()
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| ())?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(())
    }
}

/// `MAX_PATCH_BYTES` (diff-patch.ts): beyond it host-service cuts the patch at a file boundary,
/// at a point that depends on how the pipe chunked the output, so such patches go to the original.
const MAX_PATCH_BYTES: usize = 32 * 1024 * 1024;
const PATCH_CONFIG: [&str; 10] = [
    "-c",
    "diff.mnemonicPrefix=false",
    "-c",
    "diff.noprefix=false",
    "-c",
    "diff.srcPrefix=a/",
    "-c",
    "diff.dstPrefix=b/",
    "-c",
    "core.quotePath=false",
];
const PATCH_BASE: [&str; 5] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--find-renames",
    "--unified=3",
];

/// One `runDiff` (diff-patch.ts): stdout, or `Err` when git exits non-zero with stderr.
async fn run_patch(cwd: &str, args: &[String]) -> Result<Vec<u8>, ()> {
    let output = crate::git_binary::command()
        .args(PATCH_CONFIG)
        .args(args)
        .current_dir(cwd)
        .env("LC_ALL", "C")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| ())?;
    if !output.status.success() && !output.stderr.is_empty() {
        return Err(());
    }
    Ok(output.stdout)
}

pub async fn get_diff_patch(ctx: Ctx, call: Call) -> Answer {
    let (Ok(paths), Ok(untracked), Some(query)) = (
        path_list(&call, "paths", 0, MAX_DIFF_BULK_PATHS),
        path_list(&call, "untrackedPaths", 0, MAX_DIFF_BULK_PATHS),
        DiffQuery::parse(&call),
    ) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let category = query.category.clone();
    let refs = diff_refs(&root, query).await;
    let mut args: Vec<String> = vec!["diff".into()];
    args.extend(PATCH_BASE.iter().map(|a| (*a).to_owned()));
    match (category.as_str(), &refs) {
        ("against-base", Refs::AgainstBase { origin }) => {
            args.extend([origin.clone(), "HEAD".into()])
        }
        ("commit", Refs::Commit { from, to }) => args.extend([from.clone(), to.clone()]),
        ("staged", _) => args.push("--cached".into()),
        _ => {}
    }
    if let Some(paths) = paths.filter(|p| !p.is_empty()) {
        args.push("--".into());
        args.extend(paths);
    }
    let Ok(mut patch) = run_patch(&root, &args).await else {
        return Answer::Original;
    };
    if let Some(untracked) = untracked.filter(|u| !u.is_empty()) {
        use futures_util::StreamExt;
        let sections: Vec<Vec<u8>> = futures_util::stream::iter(untracked)
            .map(|file| {
                let root = root.clone();
                async move {
                    let mut args: Vec<String> = vec!["diff".into()];
                    args.extend(PATCH_BASE.iter().map(|a| (*a).to_owned()));
                    args.extend(["--no-index".into(), "--".into(), "/dev/null".into(), file]);
                    run_patch(&root, &args).await.unwrap_or_default()
                }
            })
            .buffered(8)
            .collect()
            .await;
        for section in sections {
            patch.extend(section);
        }
    }
    if patch.len() > MAX_PATCH_BYTES {
        return Answer::Original;
    }
    Answer::Value(Output::json(
        json!({ "patch": String::from_utf8_lossy(&patch) }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_parses_like_simple_git() {
        let raw = "## main...origin/main [ahead 1]\0M  staged.rs\0 M unstaged.rs\0R  new.rs\0old.rs\0?? new dir/x.rs\0UU both.rs\0";
        let status = parse_status(raw);
        assert_eq!(status.current.as_deref(), Some("main"));
        let files: Vec<(&str, &str, &str)> = status
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.index.as_str(), f.working.as_str()))
            .collect();
        assert_eq!(status.files[2].from.as_deref(), Some("old.rs"));
        assert_eq!(status.files[0].from, None);
        assert_eq!(
            files,
            [
                ("staged.rs", "M", " "),
                ("unstaged.rs", " ", "M"),
                ("new.rs", "R", " "),
                ("new dir/x.rs", "?", "?"),
                ("both.rs", "U", "U"),
            ]
        );
        assert_eq!(
            parse_status("## No commits yet on trunk\0")
                .current
                .as_deref(),
            Some("trunk")
        );
        assert_eq!(
            parse_status("## HEAD (no branch)\0").current.as_deref(),
            Some("HEAD")
        );
    }

    #[test]
    fn diff_parsers_follow_git_helpers() {
        let names = parse_name_status("M\0a.rs\0R087\0old.rs\0new.rs\0A\0b.rs\0");
        assert_eq!(
            names[1],
            ("R".into(), "new.rs".into(), Some("old.rs".into()))
        );
        let numbers = parse_numstat("1\t2\ta.rs\0-\t-\tbin\0");
        assert_eq!(numbers["a.rs"].additions, 1);
        assert!(numbers["bin"].binary);
        let renamed = parse_numstat("3\t0\t\0old.rs\0new.rs\0");
        assert_eq!(renamed["new.rs"].additions, 3);
        assert_eq!(renamed["old.rs"].additions, 3);
    }

    #[test]
    fn safe_paths_follow_assert_safe_relative_path() {
        assert!(safe_relative_path("src/a.rs"));
        assert!(safe_relative_path("a/./b"));
        for unsafe_path in ["/etc/passwd", "../x", "a/../../x", ".", "", "a/.."] {
            assert!(!safe_relative_path(unsafe_path), "{unsafe_path:?}");
        }
    }
}
