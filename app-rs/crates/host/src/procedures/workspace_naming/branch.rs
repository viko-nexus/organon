//! The naming job's branch rename (7-10c): the probe and the rename `workspace-naming-job.ts` runs
//! in the worker pool (`gitAutomaticBranchRenamableTask`, `gitRenameBranchTask`), and the target
//! `renameAutomaticBranch` picks.

use std::time::Duration;

use super::super::git_write::run;
use super::super::workspace_create::deduplicate_branch_name;
use crate::git_env::Env;
use crate::js;

/// `GIT_TASK_TIMEOUT_MS`.
const GIT_TIMEOUT: Duration = Duration::from_secs(10);

/// `run` has no time limit; its git is killed when the wait is dropped.
async fn git(env: &Env, cwd: &str, args: &[&str]) -> Result<String, String> {
    tokio::time::timeout(GIT_TIMEOUT, run(env, cwd, args))
        .await
        .unwrap_or_else(|_| {
            Err(format!(
                "git {} did not end in {} seconds",
                args.join(" "),
                GIT_TIMEOUT.as_secs()
            ))
        })
}

/// `ref.replace(/^refs\/remotes\/[^/]+\//, "")`.
fn without_remote(refname: &str) -> &str {
    refname
        .strip_prefix("refs/remotes/")
        .and_then(|rest| rest.split_once('/'))
        .filter(|(remote, _)| !remote.is_empty())
        .map_or(refname, |(_, name)| name)
}

/// `gitAutomaticBranchRenamableTask`: the worktree is on `branch`, which tracks nothing and has
/// no namesake on any remote. `None` when git fails, which says nothing about the branch.
pub(super) async fn can_rename(env: &Env, worktree: &str, branch: &str) -> Option<bool> {
    let local = format!("refs/heads/{branch}");
    let head = ["branch", "--show-current"];
    let upstream = ["for-each-ref", "--format=%(upstream)", &local];
    let remotes = ["for-each-ref", "--format=%(refname)", "refs/remotes"];
    let (head, upstream, remotes) = tokio::join!(
        git(env, worktree, &head),
        git(env, worktree, &upstream),
        git(env, worktree, &remotes),
    );
    let (head, upstream, remotes) = (head.ok()?, upstream.ok()?, remotes.ok()?);
    let on_remote = remotes.split('\n').any(|r| without_remote(r) == branch);
    Some(js::trim(&head) == branch && js::trim(&upstream).is_empty() && !on_remote)
}

/// `renameAutomaticBranch`'s target: `<name>-<id8>` under the old branch's prefix, unused by the
/// repository's other branches.
pub(super) fn target_branch(
    old: &str,
    name: &str,
    workspace_id: &str,
    branches: &[String],
) -> String {
    let candidate = format!("{name}-{}", js::slice_utf16(workspace_id, 8));
    let prefixed = match old.rfind('/') {
        Some(slash) if slash > 0 => {
            let prefix = &old[..slash];
            let bare = candidate
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(&candidate);
            format!("{prefix}/{bare}")
        }
        _ => candidate,
    };
    let others: Vec<String> = branches.iter().filter(|b| *b != old).cloned().collect();
    deduplicate_branch_name(&prefixed, &others)
}

/// `gitRenameBranchTask`.
pub(super) async fn rename(env: &Env, worktree: &str, from: &str, to: &str) -> Result<(), String> {
    git(env, worktree, &["branch", "-m", from, to])
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procedures::git_write::tests::{repo, test_env};

    fn git_in(root: &str, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    }

    #[test]
    fn the_target_keeps_the_old_prefix_and_takes_a_free_name() {
        let taken = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let id = "0123456789abcdef";
        assert_eq!(
            target_branch("organon/fix-the-login", "fix-login", id, &[]),
            "organon/fix-login-01234567"
        );
        // A name that already carries the prefix gets it once.
        assert_eq!(
            target_branch("team/a/old", "team/a/fix", id, &[]),
            "team/a/fix-01234567"
        );
        assert_eq!(target_branch("old", "fix", id, &[]), "fix-01234567");
        assert_eq!(target_branch("/old", "fix", id, &[]), "fix-01234567");
        // Taken by another branch, ignoring case; the old branch itself does not count.
        assert_eq!(
            target_branch("p/old", "fix", id, &taken(&["p/FIX-01234567", "p/old"])),
            "p/fix-01234567-2"
        );
        assert_eq!(
            target_branch("p/fix-01234567", "fix", id, &taken(&["p/fix-01234567"])),
            "p/fix-01234567"
        );
        assert_eq!(without_remote("refs/remotes/origin/a/b"), "a/b");
        assert_eq!(without_remote("refs/remotes//a"), "refs/remotes//a");
    }

    /// Only a branch the worktree is on, which tracks nothing and is on no remote, is renamed.
    #[tokio::test]
    async fn only_an_unpushed_current_branch_is_renamable() -> std::io::Result<()> {
        let (_dir, root) = repo()?;
        let remote = tempfile::tempdir()?;
        let remote_path = remote.path().to_str().unwrap();
        git_in(remote_path, &["init", "-q", "--bare"]);
        git_in(&root, &["remote", "add", "origin", remote_path]);
        let env = test_env();
        git_in(&root, &["switch", "-q", "-c", "organon/fix"]);
        assert_eq!(can_rename(&env, &root, "organon/fix").await, Some(true));
        assert_eq!(
            can_rename(&env, &root, "main").await,
            Some(false),
            "not the HEAD"
        );

        // A namesake on a remote, pushed from another branch.
        git_in(&root, &["push", "-q", "origin", "main:organon/fix"]);
        assert_eq!(can_rename(&env, &root, "organon/fix").await, Some(false));
        git_in(&root, &["push", "-q", "origin", "--delete", "organon/fix"]);
        assert_eq!(can_rename(&env, &root, "organon/fix").await, Some(true));

        // An upstream of another name.
        git_in(&root, &["push", "-q", "origin", "main"]);
        git_in(&root, &["branch", "-q", "-u", "origin/main", "organon/fix"]);
        assert_eq!(can_rename(&env, &root, "organon/fix").await, Some(false));

        let plain = tempfile::tempdir()?;
        let plain = plain.path().to_str().unwrap();
        assert_eq!(
            can_rename(&env, plain, "organon/fix").await,
            None,
            "git failed"
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_rename_moves_the_branch() -> std::io::Result<()> {
        let (_dir, root) = repo()?;
        let env = test_env();
        git_in(&root, &["switch", "-q", "-c", "organon/old"]);
        rename(&env, &root, "organon/old", "organon/new-01234567")
            .await
            .unwrap();
        let head = run(&env, &root, &["branch", "--show-current"])
            .await
            .unwrap();
        assert_eq!(head.trim(), "organon/new-01234567");
        assert!(rename(&env, &root, "organon/old", "x").await.is_err());
        Ok(())
    }
}
