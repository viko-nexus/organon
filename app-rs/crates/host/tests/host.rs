use std::path::Path;
use std::process::Command;
use std::time::Duration;

use futures_util::StreamExt;
use organon_next_host::db::Workspace;
use organon_next_host::git::{WorkspaceRefs, WorkspaceUpstream, read_workspace_refs};
use organon_next_host::host::{Host, router, start_watching};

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

fn workspace(id: &str, path: &Path) -> Workspace {
    Workspace {
        id: id.into(),
        project_id: Some("p".into()),
        worktree_path: path.canonicalize().expect("canonical path"),
        name: id.into(),
        kind: "local".into(),
        stored_refs: WorkspaceRefs {
            branch: None,
            head_sha: None,
            upstream: None,
        },
    }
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

async fn serve(host: std::sync::Arc<Host>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, router(host)).await });
    format!("127.0.0.1:{}", addr.port())
}

async fn get(addr: &str, path: &str, token: Option<&str>) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let request = format!("GET {path} HTTP/1.1\r\nHost: x\r\n{auth}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).await.expect("read");
    let code = response[9..12].parse().expect("status code");
    let body = response
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    (code, body)
}

#[tokio::test]
async fn serves_health_openly_and_the_rest_behind_the_secret() {
    let repo = repo_with_upstream();
    let host = Host::new(vec![workspace("w1", repo.path())], "s3cret".into());
    let addr = serve(host).await;

    assert_eq!(get(&addr, "/health", None).await.0, 200);
    assert_eq!(get(&addr, "/workspaces", None).await.0, 401);
    assert_eq!(get(&addr, "/workspaces", Some("wrong!")).await.0, 401);

    let (code, body) = get(&addr, "/workspaces/w1/refs", Some("s3cret")).await;
    assert_eq!(code, 200);
    assert!(body.contains("\"branch\":\"main\""), "{body}");

    let (code, body) = get(&addr, "/workspaces/w1/status", Some("s3cret")).await;
    assert_eq!(code, 200);
    assert!(body.contains("\"untracked\":0"), "{body}");

    assert_eq!(
        get(&addr, "/workspaces/nope/status", Some("s3cret"))
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn a_file_change_reaches_websocket_clients() {
    let repo = repo_with_upstream();
    let host = Host::new(vec![workspace("w1", repo.path())], "s3cret".into());
    let _watcher = start_watching(host.clone()).expect("watch");
    let addr = serve(host).await;

    assert!(
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=bad"))
            .await
            .is_err()
    );
    let (mut socket, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=s3cret"))
            .await
            .expect("ws connect");

    tokio::time::sleep(Duration::from_millis(500)).await;
    std::fs::write(repo.path().join("b.txt"), "b").expect("write");

    let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
        .await
        .expect("an event within 10 s")
        .expect("stream open")
        .expect("message");
    let text = message.into_text().expect("text");
    assert!(text.contains("\"workspaceId\":\"w1\""), "{text}");
}
