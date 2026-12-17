use std::path::Path;
use std::process::Command;

use organon_next_host::git::{WorkspaceUpstream, read_workspace_refs};

fn sh_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

fn repo_with_upstream() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    sh_git(dir.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(dir.path().join("a.txt"), "a").expect("write");
    sh_git(dir.path(), &["add", "."]);
    sh_git(dir.path(), &["commit", "-q", "-m", "first"]);
    sh_git(
        dir.path(),
        &["remote", "add", "origin", "git@github.com:acme/foo.git"],
    );
    sh_git(dir.path(), &["config", "branch.main.remote", "origin"]);
    sh_git(
        dir.path(),
        &["config", "branch.main.merge", "refs/heads/feature"],
    );
    dir
}

#[tokio::test]
async fn reads_branch_head_and_tracked_upstream() {
    let repo = repo_with_upstream();
    let refs = read_workspace_refs(repo.path()).await.expect("refs");
    assert_eq!(refs.branch.as_deref(), Some("main"));
    assert_eq!(refs.head_sha.as_ref().map(String::len), Some(40));
    assert_eq!(
        refs.upstream,
        Some(WorkspaceUpstream {
            owner: "acme".into(),
            name: "foo".into(),
            branch: "feature".into()
        })
    );
}

#[tokio::test]
async fn unborn_head_has_a_branch_but_no_sha() {
    let dir = tempfile::tempdir().expect("tempdir");
    sh_git(dir.path(), &["init", "-q", "-b", "main"]);
    let refs = read_workspace_refs(dir.path()).await.expect("refs");
    assert_eq!(refs.branch.as_deref(), Some("main"));
    assert_eq!(refs.head_sha, None);
    assert_eq!(refs.upstream, None);
}
