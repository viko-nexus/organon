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
async fn git(cwd: &str, args: &[&str]) -> Result<String, ()> {
    let output = tokio::process::Command::new("git")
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

/// `resolveWorktreePath` (git/utils/resolve-worktree.ts) for the case it returns a path: the
/// workspace exists and its worktree is a readable directory. Anything else is the original's
/// error to give.
async fn worktree(ctx: &Ctx, call: &Call, key: &str) -> Option<String> {
    let id = input_string(call, key)?;
    let row = read_db(ctx, move |conn| find_workspace(conn, &id)).await??;
    let path = text(&row, "worktreePath")
        .filter(|p| !p.is_empty())?
        .to_owned();
    let readable = std::fs::metadata(&path).ok()?.is_dir() && std::fs::read_dir(&path).is_ok();
    readable.then_some(path)
}

/// An optional string input: `Ok(None)` when absent, `Err` for any other type.
fn optional_string(call: &Call, key: &str) -> Result<Option<String>, ()> {
    match call.input_json().and_then(|i| i.get(key)) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

/// simple-git 4's `status()`: `git status --porcelain -b -u --null`, parsed as its
/// `StatusSummary` parser does, keeping what `workspace.gitStatus` returns.
pub(crate) struct Status {
    pub current: Option<String>,
    pub files: Vec<(String, String, String)>,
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
        let path = if index == 'R' || working == 'R' {
            match path.split_once('\0') {
                Some((to, from)) if !to.is_empty() && !from.is_empty() => to.to_owned(),
                _ => path.clone(),
            }
        } else {
            path
        };
        status
            .files
            .push((path, index.to_string(), working.to_string()));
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
        .map(
            |(path, index, working)| json!({ "path": path, "index": index, "workingDir": working }),
        )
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

/// `resolveBaseComparison` (git-helpers.ts), the `baseRef` part. `""` as the explicit branch,
/// or an empty `origin/HEAD`, stops the search like JavaScript's `??` does.
async fn base_ref(cwd: &str, explicit: Option<String>) -> Option<String> {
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
    let remote = git(
        cwd,
        &["config", "--get", &format!("branch.{branch}.remote")],
    )
    .await;
    let merge = git(cwd, &["config", "--get", &format!("branch.{branch}.merge")]).await;
    if let (Ok(remote), Ok(merge)) = (remote, merge) {
        let merge = js::trim(&merge);
        let remote_branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
        let remote = js::trim(&remote);
        if !remote.is_empty() && !remote_branch.is_empty() {
            return Some(if remote == "." {
                remote_branch.to_owned()
            } else {
                format!("{remote}/{remote_branch}")
            });
        }
    }
    Some(format!("origin/{branch}"))
}

pub async fn list_commits(ctx: Ctx, call: Call) -> Answer {
    let Ok(explicit) = optional_string(&call, "baseBranch") else {
        return Answer::Original;
    };
    let Some(path) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let base = base_ref(&path, explicit)
        .await
        .unwrap_or_else(|| "HEAD".into());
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
fn file_status(code: &str) -> &'static str {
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

struct Numstat {
    additions: i64,
    deletions: i64,
    binary: bool,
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
fn parse_numstat(raw: &str) -> HashMap<String, Numstat> {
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
fn parse_name_status(raw: &str) -> Vec<(String, String, Option<String>)> {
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
            if file.is_empty() {
                continue;
            }
            let stats = numstat.get(&file);
            if old.is_none() {
                meta.insert(
                    format!("files.{}.oldPath", files.len()),
                    json!(["undefined"]),
                );
            }
            files.push(json!({
                "path": file,
                "oldPath": old,
                "status": file_status(&status),
                "additions": stats.map_or(0, |s| s.additions),
                "deletions": stats.map_or(0, |s| s.deletions),
                "isBinary": stats.is_some_and(|s| s.binary),
            }));
        }
    }
    Answer::Value(Output::Value {
        json: json!({ "files": files }),
        meta,
    })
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
fn safe_relative_path(path: &str) -> bool {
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

pub async fn get_diff(ctx: Ctx, call: Call) -> Answer {
    let (Some(file), Some(category)) =
        (input_string(&call, "path"), input_string(&call, "category"))
    else {
        return Answer::Original;
    };
    let (Ok(base), Ok(commit), Ok(from)) = (
        optional_string(&call, "baseBranch"),
        optional_string(&call, "commitHash"),
        optional_string(&call, "fromHash"),
    ) else {
        return Answer::Original;
    };
    let known = matches!(
        category.as_str(),
        "against-base" | "staged" | "unstaged" | "commit"
    );
    if !known || !safe_relative_path(&file) || (category == "commit" && commit.is_none()) {
        return Answer::Original;
    }
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let (old, new) = match category.as_str() {
        "against-base" => {
            let base = base_ref(&root, base).await.unwrap_or_else(|| "HEAD".into());
            let origin = match git(&root, &["merge-base", &base, "HEAD"]).await {
                Ok(out) => js::trim(&out).to_owned(),
                Err(()) => base,
            };
            (
                show(&root, format!("{origin}:{file}")).await,
                show(&root, format!("HEAD:{file}")).await,
            )
        }
        "staged" => (
            show(&root, format!("HEAD:{file}")).await,
            show(&root, format!(":0:{file}")).await,
        ),
        "commit" => {
            let commit = commit.unwrap_or_default();
            // `??`: an empty fromHash is kept, unlike getCommitFiles' `||`.
            let from = from.unwrap_or_else(|| format!("{commit}^"));
            (
                show(&root, format!("{from}:{file}")).await,
                show(&root, format!("{commit}:{file}")).await,
            )
        }
        _ => {
            let on_disk = std::fs::read(format!("{root}/{file}"))
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            (show(&root, format!(":0:{file}")).await, on_disk)
        }
    };
    let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
    Answer::Value(Output::json(json!({
        "oldFile": { "name": name, "contents": old },
        "newFile": { "name": name, "contents": new },
    })))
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
            .map(|(p, i, w)| (p.as_str(), i.as_str(), w.as_str()))
            .collect();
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
