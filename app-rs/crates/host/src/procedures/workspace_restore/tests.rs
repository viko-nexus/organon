//! The worker task's outcomes on scratch repositories with a bare origin. No network: the
//! unreachable remote is a folder that does not exist.

use super::*;
use crate::procedures::git_write::tests::test_env;

fn env() -> Env {
    let mut env = test_env();
    env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
    env.extend(
        [
            ("GIT_AUTHOR_NAME", "T"),
            ("GIT_AUTHOR_EMAIL", "t@t"),
            ("GIT_COMMITTER_NAME", "T"),
            ("GIT_COMMITTER_EMAIL", "t@t"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    env
}

fn git(cwd: &str, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A project on `main` with a local branch `feat`, and a bare origin that also holds
/// `remote-only`.
fn project() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let root = root.to_str().unwrap().to_owned();
    let repo = format!("{root}/repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(format!("{repo}/a.txt"), "a").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "one"]);
    git(&repo, &["branch", "feat"]);
    git(&root, &["init", "-q", "--bare", "origin.git"]);
    git(
        &repo,
        &["remote", "add", "origin", &format!("{root}/origin.git")],
    );
    git(&repo, &["push", "-q", "origin", "main"]);
    git(
        &format!("{root}/origin.git"),
        &["branch", "remote-only", "main"],
    );
    (dir, root)
}

async fn restore(root: &str, branch: &str, remote: &str) -> Outcome {
    let (repo, worktree) = (format!("{root}/repo"), format!("{root}/wt/{branch}"));
    let task = Task {
        repo: &repo,
        worktree: &worktree,
        branch,
        remote,
        sparse_paths: &[],
    };
    restore_worktree(&env(), &task).await
}

#[tokio::test]
async fn a_local_branch_is_checked_out_again_once() {
    let (_dir, root) = project();
    assert_eq!(restore(&root, "feat", "origin").await, Outcome::Restored);
    let worktree = format!("{root}/wt/feat");
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "feat");
    assert_eq!(
        git(&worktree, &["config", "--local", "push.autoSetupRemote"]),
        "true"
    );
    assert_eq!(
        restore(&root, "feat", "origin").await,
        Outcome::AlreadyRegistered
    );
}

#[tokio::test]
async fn a_branch_only_on_the_remote_is_fetched_and_tracked() {
    let (_dir, root) = project();
    assert_eq!(
        restore(&root, "remote-only", "origin").await,
        Outcome::Restored
    );
    let worktree = format!("{root}/wt/remote-only");
    assert_eq!(
        git(&worktree, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/remote-only"
    );
}

#[tokio::test]
async fn a_branch_checked_out_elsewhere_or_a_taken_folder_is_refused() {
    let (_dir, root) = project();
    let other = format!("{root}/other");
    git(
        &format!("{root}/repo"),
        &["worktree", "add", "-q", &other, "feat"],
    );
    assert_eq!(
        restore(&root, "feat", "origin").await,
        Outcome::RegisteredElsewhere(other)
    );
    std::fs::create_dir_all(format!("{root}/wt/main")).unwrap();
    git(&format!("{root}/repo"), &["checkout", "-q", "--detach"]);
    assert_eq!(
        restore(&root, "main", "origin").await,
        Outcome::PathOccupied
    );
}

#[tokio::test]
async fn a_branch_nowhere_is_missing_and_an_unreachable_remote_failed() {
    let (_dir, root) = project();
    assert_eq!(
        restore(&root, "gone", "origin").await,
        Outcome::BranchMissing
    );
    let repo = format!("{root}/repo");
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "origin",
            &format!("{root}/nowhere.git"),
        ],
    );
    assert_eq!(restore(&root, "gone", "origin").await, Outcome::FetchFailed);
    git(&repo, &["remote", "remove", "origin"]);
    assert_eq!(
        restore(&root, "gone", "origin").await,
        Outcome::BranchMissing
    );
    assert!(!std::path::Path::new(&format!("{root}/wt")).exists());
}

#[tokio::test]
async fn another_remote_goes_to_the_original() {
    let (_dir, root) = project();
    assert_eq!(restore(&root, "feat", "upstream").await, Outcome::HandBack);
    assert!(!std::path::Path::new(&format!("{root}/wt")).exists());
}
