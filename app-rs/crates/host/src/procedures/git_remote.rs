//! `git` network writes (trpc/router/git/git.ts, wave 3d first part): `fetchBranches` and
//! `push`, the worker pool's `gitFetchBranchesTask` and `gitPushTask` with git's environment
//! resolved as the original resolves it (`git_env`), credentials included.
//!
//! A failure of the fetch or the push is answered here, as `rethrowEnvironmentalGitError` and
//! `permissionDeniedMiddleware` answer it: running either again would reach the remote again,
//! and a push runs the user's `pre-push` hook and may have moved some refs. A failure before
//! that (reading the refs) changes nothing and goes to the original.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{Map, Value, json};

use super::git::worktree;
use super::git_write::{Failure, failure_answer, input, mark, run};
use super::{Answer, Ctx, read_db};
use crate::git_env::Env;
use crate::trpc::{Call, Output, procedure_error};

/// These tasks run in the pool with `{ timeoutMs: 120_000 }`, as `gitCheckoutBranchTask` does.
pub(super) const NETWORK_LIMIT: Duration = Duration::from_secs(120);

pub(super) fn timed_out(task: &str) -> String {
    format!("[host-worker] Task \"git/{task}\" timed out after 120000ms")
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

/// The patterns of classify-git-error.ts, in its order. JavaScript's `m` flag ends a line at
/// `\r` as well as `\n`, which `R` gives here.
struct Patterns {
    not_git_repo: Regex,
    not_a_work_tree: Regex,
    cwd_gone: Regex,
    base_dir_missing: Regex,
    storage: [Regex; 3],
    tools_missing: [Regex; 2],
    license: Regex,
    filter_helper: Regex,
    damaged: [Regex; 2],
    push_refused: Regex,
    push_src_refspec: Regex,
}

static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| Patterns {
    not_git_repo: regex(
        r"(?imR)not a git repository|^fatal: gitfile does not point to a valid repository: ",
    ),
    not_a_work_tree: regex(r"(?i)this operation must be run in a work tree"),
    cwd_gone: regex(r"(?i)unable to read current working directory: no such file or directory"),
    base_dir_missing: regex(r"(?i)cannot use simple-git on a directory that does not exist"),
    storage: [
        regex(r"(?i)unable to read current working directory"),
        regex(r"(?mR)unable to map index file: Operation (?:timed out|canceled)$"),
        regex(r"(?mR)^fatal: mmap failed: Operation (?:timed out|canceled)$"),
    ],
    tools_missing: [
        regex(r"(?imR)^xcode-select: .*no developer tools were found"),
        regex(
            r"(?imR)^xcode-select: Failed to locate 'git', requesting installation of command line developer tools\.$",
        ),
    ],
    license: regex(
        r"\AYou have not agreed to the Xcode license agreements\. Please run 'sudo xcodebuild -license' from within a Terminal window to review and agree to the Xcode and Apple SDKs license\.\n?\z",
    ),
    filter_helper: regex(
        r"(?imR)filter-process.*: command not found$[\s\S]*?^fatal: the remote end hung up unexpectedly",
    ),
    damaged: [
        regex(r"(?i)unable to read tree \(?[0-9a-f]{7,64}\)?"),
        regex(r"(?imR)^fatal: '.*/\.git' not recognized as a git repository$"),
    ],
    push_refused: regex(r"(?imR)^error: failed to push some refs to '"),
    push_src_refspec: regex(r"(?imR)^error: src refspec .* does not match any$"),
});

/// What `rethrowEnvironmentalGitError` throws for `message`: the code, and the
/// `gitEnvironment` reason the error formatter writes when the cause is `GIT_ENVIRONMENT`.
#[derive(Debug, PartialEq)]
struct Classified {
    code: &'static str,
    environment: Option<Option<&'static str>>,
}

fn classify(message: &str) -> Option<Classified> {
    let p = &*PATTERNS;
    let is = |code, environment| Some(Classified { code, environment });
    if p.not_git_repo.is_match(message) {
        return is("BAD_REQUEST", None);
    }
    if p.not_a_work_tree.is_match(message)
        || p.cwd_gone.is_match(message)
        || p.base_dir_missing.is_match(message)
    {
        return is("NOT_FOUND", None);
    }
    if p.storage.iter().any(|r| r.is_match(message)) {
        return is("PRECONDITION_FAILED", Some(None));
    }
    if p.tools_missing.iter().any(|r| r.is_match(message)) {
        return is(
            "PRECONDITION_FAILED",
            Some(Some("COMMAND_LINE_TOOLS_MISSING")),
        );
    }
    if p.license.is_match(message) {
        return is(
            "PRECONDITION_FAILED",
            Some(Some("XCODE_LICENSE_NOT_ACCEPTED")),
        );
    }
    if p.filter_helper.is_match(message) {
        return is("PRECONDITION_FAILED", Some(None));
    }
    if p.damaged.iter().any(|r| r.is_match(message)) {
        return is("PRECONDITION_FAILED", None);
    }
    if p.push_refused.is_match(message) && !p.push_src_refspec.is_match(message) {
        return is("PRECONDITION_FAILED", None);
    }
    None
}

/// A failed task as the original answers it: classified, or simple-git's text as an
/// `INTERNAL_SERVER_ERROR` (`FORBIDDEN` for a refused permission).
pub(super) fn git_failure(message: String, path: &str) -> Answer {
    environmental(&message, path).unwrap_or_else(|| failure_answer(Failure::Git(message), path))
}

/// What `rethrowEnvironmentalGitError` throws for `message`; `None` when it lets it pass.
pub(super) fn environmental(message: &str, path: &str) -> Option<Answer> {
    let classified = classify(message)?;
    let (mut shape, mut meta) = procedure_error(classified.code, message, path);
    if let Some(reason) = classified.environment {
        shape["data"]["gitEnvironment"] = json!({ "kind": "GIT_ENVIRONMENT", "reason": reason });
        meta.remove("data.gitEnvironment");
    }
    Some(Answer::Error(shape, meta))
}

/// `isGitToolsMissingError`: the macOS `git` stub refused to run.
pub(super) fn tools_missing(message: &str) -> bool {
    PATTERNS.tools_missing.iter().any(|r| r.is_match(message))
}

pub(super) fn bad_request(message: &str, path: &str) -> Answer {
    let (shape, meta) = procedure_error("BAD_REQUEST", message, path);
    Answer::Error(shape, meta)
}

/// `branchName`: a string of at least one character that does not start with `-`.
pub(super) fn branch_name(value: &Value) -> Option<String> {
    let name = value.as_str()?;
    (!name.is_empty() && !name.starts_with('-')).then(|| name.to_owned())
}

/// `branches: z.array(branchName).max(20)`, `missingOnly: z.boolean().default(false)`.
fn fetch_input(input: &Map<String, Value>) -> Option<(Vec<String>, bool)> {
    let branches = input.get("branches")?.as_array()?;
    if branches.len() > 20 {
        return None;
    }
    let branches = branches
        .iter()
        .map(branch_name)
        .collect::<Option<Vec<_>>>()?;
    let missing_only = match input.get("missingOnly") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return None,
    };
    Some((branches, missing_only))
}

/// `knownBranchNames`: local branches and origin's, without their ref prefix.
pub(super) async fn known_branches(env: &Env, root: &str) -> Result<Vec<String>, String> {
    let refs = run(
        env,
        root,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes/origin",
        ],
    )
    .await?;
    Ok(refs
        .split('\n')
        .map(|r| {
            let name = r
                .strip_prefix("refs/heads/")
                .or_else(|| r.strip_prefix("refs/remotes/origin/"))
                .unwrap_or(r);
            crate::js::trim(name).to_owned()
        })
        .filter(|n| !n.is_empty())
        .collect())
}

enum Fetched {
    Done(Vec<String>),
    /// Reading the refs failed: nothing was fetched.
    Unstarted,
    Failed(String),
    TimedOut,
}

/// `gitFetchBranchesTask` within `limit`.
async fn fetch_in(
    root: &str,
    env: &Env,
    branches: Vec<String>,
    missing_only: bool,
    limit: Duration,
) -> Fetched {
    let task = async {
        let mut wanted = branches;
        if missing_only {
            let Ok(known) = known_branches(env, root).await else {
                return Fetched::Unstarted;
            };
            wanted.retain(|b| !known.contains(b));
        }
        if !wanted.is_empty() {
            let mut args = vec!["fetch", "origin"];
            args.extend(wanted.iter().map(String::as_str));
            if let Err(text) = run(env, root, &args).await {
                return Fetched::Failed(text);
            }
        }
        Fetched::Done(wanted)
    };
    tokio::time::timeout(limit, task)
        .await
        .unwrap_or(Fetched::TimedOut)
}

pub async fn fetch_branches(ctx: Ctx, call: Call) -> Answer {
    let Some((input, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some((branches, missing_only)) = fetch_input(&input) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let env = crate::git_env::for_repo(&root).await;
    match fetch_in(&root, &env, branches, missing_only, NETWORK_LIMIT).await {
        Fetched::Done(fetched) => {
            if !fetched.is_empty() {
                mark(&bridge, id).await;
            }
            Answer::Value(Output::json(json!({ "fetched": fetched })))
        }
        Fetched::Unstarted => Answer::Original,
        Fetched::Failed(text) => git_failure(text, &call.path),
        Fetched::TimedOut => git_failure(timed_out("fetchBranches"), &call.path),
    }
}

/// simple-git's `getRemotes(false)`: the first word of each line of `git remote`, kept once,
/// in the order a JavaScript object keeps its keys (array indexes first, ascending).
fn remote_names(stdout: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in stdout.split('\n') {
        let line = crate::js::trim(line);
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    let index = |key: &str| -> Option<u64> {
        let canonical =
            key == "0" || (!key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit()));
        key.parse::<u64>()
            .ok()
            .filter(|n| canonical && *n < u64::from(u32::MAX))
    };
    let (mut indexes, others): (Vec<String>, Vec<String>) =
        names.into_iter().partition(|n| index(n).is_some());
    indexes.sort_by_key(|n| index(n));
    indexes.extend(others);
    indexes
}

enum Pushed {
    Done,
    Refused(&'static str),
    Failed(String),
    TimedOut,
}

/// `gitPushTask` within `limit`.
async fn push_in(root: &str, env: &Env, linked_head: Option<&str>, limit: Duration) -> Pushed {
    let task = async {
        let branch = run(env, root, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .map(|out| crate::js::trim(&out).to_owned())
            .unwrap_or_default();
        if branch.is_empty() || branch == "HEAD" {
            return Pushed::Refused("Cannot push with a detached HEAD");
        }
        let upstream = run(env, root, &["rev-parse", "--abbrev-ref", "@{upstream}"])
            .await
            .ok()
            .map(|out| crate::js::trim(&out).to_owned());
        let configured = run(env, root, &["config", &format!("branch.{branch}.remote")])
            .await
            .map(|out| crate::js::trim(&out).to_owned())
            .unwrap_or_default();
        let upstream = upstream.filter(|_| !configured.is_empty() && configured != ".");
        let upstream_branch =
            upstream
                .as_ref()
                .map(|r| match r.strip_prefix(&format!("{configured}/")) {
                    Some(rest) => rest.to_owned(),
                    None => r.split('/').skip(1).collect::<Vec<_>>().join("/"),
                });
        let push = |args: Vec<String>| async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            match run(env, root, &args).await {
                Ok(_) => Pushed::Done,
                Err(text) => Pushed::Failed(text),
            }
        };
        if upstream_branch.as_deref() == Some(branch.as_str()) {
            return push(vec!["push".into()]).await;
        }
        let remotes = run(env, root, &["remote"])
            .await
            .map(|out| remote_names(&out))
            .unwrap_or_default();
        let fallback = remotes
            .iter()
            .find(|r| *r == "origin")
            .or_else(|| remotes.first())
            .cloned();
        let remote = if upstream.is_some() {
            Some(configured.clone())
        } else {
            fallback
        };
        let Some(remote) = remote else {
            return Pushed::Refused("No git remote to push to");
        };
        if let Some(upstream_branch) = upstream_branch.filter(|u| Some(u.as_str()) == linked_head) {
            return push(vec![
                "push".into(),
                remote,
                format!("HEAD:refs/heads/{upstream_branch}"),
            ])
            .await;
        }
        push(vec![
            "push".into(),
            "--set-upstream".into(),
            remote,
            format!("HEAD:refs/heads/{branch}"),
        ])
        .await
    };
    tokio::time::timeout(limit, task)
        .await
        .unwrap_or(Pushed::TimedOut)
}

/// The head branch of the workspace's linked pull request; `None` when the database cannot
/// be read.
async fn linked_head(ctx: &Ctx, workspace_id: String) -> Option<Option<String>> {
    read_db(ctx, move |conn| {
        use rusqlite::OptionalExtension;
        let pr: Option<Option<String>> = conn
            .query_row(
                "select \"pull_request_id\" from \"workspaces\" where \"workspaces\".\"id\" = ?1 limit 1",
                [&workspace_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(pr) = pr.flatten() else {
            return Ok(None);
        };
        conn.query_row(
            "select \"head_branch\" from \"pull_requests\" where \"pull_requests\".\"id\" = ?1 limit 1",
            [&pr],
            |r| r.get(0),
        )
        .optional()
    })
    .await
}

pub async fn push(ctx: Ctx, call: Call) -> Answer {
    let Some((_, id, bridge)) = input(&ctx, &call) else {
        return Answer::Original;
    };
    let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
        return Answer::Original;
    };
    let Some(head) = linked_head(&ctx, id.clone()).await else {
        return Answer::Original;
    };
    let env = crate::git_env::for_repo(&root).await;
    match push_in(&root, &env, head.as_deref(), NETWORK_LIMIT).await {
        Pushed::Done => {
            mark(&bridge, id).await;
            Answer::Value(Output::json(json!({ "success": true })))
        }
        Pushed::Refused(message) => bad_request(message, &call.path),
        Pushed::Failed(text) => git_failure(text, &call.path),
        Pushed::TimedOut => git_failure(timed_out("push"), &call.path),
    }
}

#[cfg(test)]
mod tests {
    use super::super::git_write::tests::{hook, repo, test_env};
    use super::*;

    fn code(message: &str) -> Option<(&'static str, Option<Option<&'static str>>)> {
        classify(message).map(|c| (c.code, c.environment))
    }

    #[test]
    fn failures_are_classified_as_classify_git_error_does() {
        assert_eq!(
            code("fatal: not a git repository (or any of the parent directories): .git\n"),
            Some(("BAD_REQUEST", None))
        );
        assert_eq!(
            code("x\r\nfatal: gitfile does not point to a valid repository: /r/.git\n"),
            Some(("BAD_REQUEST", None))
        );
        assert_eq!(
            code("fatal: this operation must be run in a work tree\n"),
            Some(("NOT_FOUND", None))
        );
        assert_eq!(
            code("Cannot use simple-git on a directory that does not exist"),
            Some(("NOT_FOUND", None))
        );
        assert_eq!(
            code("fatal: unable to read current working directory: Operation not permitted\n"),
            Some(("PRECONDITION_FAILED", Some(None)))
        );
        assert_eq!(
            code("xcode-select: note: No developer tools were found, requesting install.\n"),
            Some((
                "PRECONDITION_FAILED",
                Some(Some("COMMAND_LINE_TOOLS_MISSING"))
            ))
        );
        let license = "You have not agreed to the Xcode license agreements. Please run 'sudo xcodebuild -license' from within a Terminal window to review and agree to the Xcode and Apple SDKs license.\n";
        assert_eq!(
            code(license),
            Some((
                "PRECONDITION_FAILED",
                Some(Some("XCODE_LICENSE_NOT_ACCEPTED"))
            ))
        );
        assert_eq!(code(&format!("hook output\n{license}")), None);
        assert_eq!(
            code(
                "git-lfs filter-process: git-lfs: command not found\nfatal: the remote end hung up unexpectedly\n"
            ),
            Some(("PRECONDITION_FAILED", Some(None)))
        );
        assert_eq!(
            code("fatal: unable to read tree (0123abcd)\n"),
            Some(("PRECONDITION_FAILED", None))
        );
        let refused = "To /r/origin.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to '/r/origin.git'\n";
        assert_eq!(code(refused), Some(("PRECONDITION_FAILED", None)));
        assert_eq!(
            code(
                "error: src refspec nope does not match any\nerror: failed to push some refs to 'o'\n"
            ),
            None
        );
        assert_eq!(code("fatal: couldn't find remote ref nope\n"), None);
        assert_eq!(
            code("fatal: 'origin' does not appear to be a git repository\n"),
            None
        );
    }

    #[test]
    fn an_environment_failure_carries_its_reason() {
        let Answer::Error(shape, meta) = git_failure(
            "xcode-select: Failed to locate 'git', requesting installation of command line developer tools.\n".into(),
            "git.push",
        ) else {
            panic!("not an error");
        };
        assert_eq!(shape["data"]["code"], "PRECONDITION_FAILED");
        assert_eq!(
            shape["data"]["gitEnvironment"],
            json!({ "kind": "GIT_ENVIRONMENT", "reason": "COMMAND_LINE_TOOLS_MISSING" })
        );
        assert!(!meta.contains_key("data.gitEnvironment"));
        let Answer::Error(plain, _) = git_failure("fatal: boom\n".into(), "git.push") else {
            panic!("not an error");
        };
        assert_eq!(plain["data"]["code"], "INTERNAL_SERVER_ERROR");
        assert_eq!(plain["message"], "fatal: boom\n");
    }

    #[test]
    fn fetch_input_follows_the_schema() {
        let read = |v: Value| fetch_input(v.as_object().unwrap_or(&Map::new()));
        assert_eq!(
            read(json!({ "branches": ["a", "b/c"] })),
            Some((vec!["a".into(), "b/c".into()], false))
        );
        assert_eq!(
            read(json!({ "branches": [], "missingOnly": true })),
            Some((vec![], true))
        );
        assert_eq!(read(json!({ "branches": ["--upload-pack=x"] })), None);
        assert_eq!(read(json!({ "branches": [""] })), None);
        assert_eq!(
            read(json!({ "branches": ["a"], "missingOnly": null })),
            None
        );
        assert_eq!(read(json!({ "branches": vec!["a"; 21] })), None);
        assert_eq!(read(json!({ "missingOnly": true })), None);
    }

    #[test]
    fn remotes_keep_the_order_simple_git_gives_them() {
        assert_eq!(remote_names("origin\nupstream\n"), ["origin", "upstream"]);
        assert_eq!(remote_names("zed\n10\n2\n02\n"), ["2", "10", "zed", "02"]);
        assert!(remote_names("\n").is_empty());
    }

    fn git(root: &str, args: &[&str]) -> std::io::Result<String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// A repository with a bare origin that holds `main` and `remote-only`. The origin is in
    /// a folder of its own, removed with it.
    fn with_origin() -> std::io::Result<([tempfile::TempDir; 2], String, String)> {
        let (dir, root) = repo()?;
        let side = tempfile::tempdir()?;
        let origin = format!("{}/origin.git", side.path().display());
        git(&root, &["init", "-q", "--bare", &origin])?;
        git(&root, &["remote", "add", "origin", &origin])?;
        git(&root, &["push", "-q", "origin", "main"])?;
        git(&origin, &["branch", "remote-only", "main"])?;
        git(&root, &["fetch", "-q", "origin", "main"])?;
        Ok(([dir, side], root, origin))
    }

    #[tokio::test]
    async fn branches_are_fetched_as_the_worker_task_does() -> std::io::Result<()> {
        let (_dirs, root, origin) = with_origin()?;
        let env = test_env();
        let limit = Duration::from_secs(20);
        let fetched = |r: Fetched| match r {
            Fetched::Done(w) => Some(w),
            _ => None,
        };
        let known = fetch_in(&root, &env, vec!["main".into()], true, limit).await;
        assert_eq!(fetched(known), Some(vec![]));
        let missing = fetch_in(
            &root,
            &env,
            vec!["main".into(), "remote-only".into()],
            true,
            limit,
        )
        .await;
        assert_eq!(fetched(missing), Some(vec!["remote-only".to_owned()]));
        assert_eq!(
            git(
                &root,
                &[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "refs/remotes/origin/remote-only"
                ]
            )?
            .len(),
            40
        );
        let Fetched::Failed(text) = fetch_in(&root, &env, vec!["nope".into()], false, limit).await
        else {
            panic!("a missing ref was fetched");
        };
        assert!(text.contains("couldn't find remote ref nope"), "{text}");
        std::fs::remove_dir_all(&origin)?;
        assert!(matches!(
            fetch_in(&root, &env, vec!["x".into()], false, limit).await,
            Fetched::Failed(_)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn a_push_picks_its_target_as_the_worker_task_does() -> std::io::Result<()> {
        let (_dirs, root, origin) = with_origin()?;
        let dir = std::path::Path::new(&root);
        let env = test_env();
        let limit = Duration::from_secs(20);
        let on_origin = |branch: &str| git(&origin, &["rev-parse", "--verify", "-q", branch]);
        git(&root, &["fetch", "-q", "origin", "remote-only"])?;
        // A workspace branch forked from origin/main is published under its own name.
        git(
            &root,
            &["checkout", "-q", "-b", "ws", "--track", "origin/main"],
        )?;
        std::fs::write(dir.join("w.txt"), "w")?;
        git(&root, &["add", "w.txt"])?;
        git(&root, &["commit", "-qm", "w"])?;
        assert!(matches!(
            push_in(&root, &env, None, limit).await,
            Pushed::Done
        ));
        assert_eq!(on_origin("ws")?, git(&root, &["rev-parse", "HEAD"])?);
        assert_eq!(on_origin("main")?, git(&root, &["rev-parse", "main"])?);
        assert_eq!(
            git(&root, &["rev-parse", "--abbrev-ref", "@{upstream}"])?,
            "origin/ws"
        );
        // Now tracking its own name: a plain push.
        std::fs::write(dir.join("w2.txt"), "w")?;
        git(&root, &["add", "w2.txt"])?;
        git(&root, &["commit", "-qm", "w2"])?;
        assert!(matches!(
            push_in(&root, &env, None, limit).await,
            Pushed::Done
        ));
        assert_eq!(on_origin("ws")?, git(&root, &["rev-parse", "HEAD"])?);
        // A pull request checkout keeps pushing to the head its upstream names.
        git(
            &root,
            &[
                "checkout",
                "-q",
                "-b",
                "alice/feature",
                "--track",
                "origin/remote-only",
            ],
        )?;
        std::fs::write(dir.join("pr.txt"), "p")?;
        git(&root, &["add", "pr.txt"])?;
        git(&root, &["commit", "-qm", "pr"])?;
        assert!(matches!(
            push_in(&root, &env, Some("remote-only"), limit).await,
            Pushed::Done
        ));
        assert_eq!(
            on_origin("remote-only")?,
            git(&root, &["rev-parse", "HEAD"])?
        );
        assert_eq!(on_origin("alice/feature")?, "");
        // A refusing pre-push hook: git's own closing line, answered as a refusal.
        hook(&root, "pre-push", "echo 'pre-push: no' >&2; exit 1")?;
        let Pushed::Failed(text) = push_in(&root, &env, Some("remote-only"), limit).await else {
            panic!("the hook did not refuse");
        };
        assert!(text.contains("pre-push: no"), "{text}");
        assert_eq!(classify(&text).map(|c| c.code), Some("PRECONDITION_FAILED"));
        // Detached, and no remote at all.
        git(&root, &["checkout", "-q", "--detach"])?;
        assert!(matches!(
            push_in(&root, &env, None, limit).await,
            Pushed::Refused("Cannot push with a detached HEAD")
        ));
        git(&root, &["checkout", "-q", "main"])?;
        git(&root, &["remote", "remove", "origin"])?;
        assert!(matches!(
            push_in(&root, &env, None, limit).await,
            Pushed::Refused("No git remote to push to")
        ));
        Ok(())
    }

    #[tokio::test]
    async fn writes_without_the_bridge_go_to_the_original() {
        let ctx = super::super::tests::ctx(&[]);
        for path in ["git.push", "git.fetchBranches"] {
            let call = Call {
                path: path.into(),
                input: Some(json!({ "json": { "workspaceId": "w", "branches": [] } })),
            };
            let answer = if path == "git.push" {
                push(ctx.clone(), call).await
            } else {
                fetch_branches(ctx.clone(), call).await
            };
            assert!(matches!(answer, Answer::Original), "{path}");
        }
    }
}
