use std::path::Path;
use std::process::Command;
use std::time::Duration;

use futures_util::StreamExt;
use organon_next_host::db::Workspace;
use organon_next_host::git::{WorkspaceRefs, WorkspaceUpstream, read_workspace_refs};
use organon_next_host::host::{Host, router, start_watching, sweep_interval};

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
    let _watcher = start_watching(host.clone()).await.expect("watch");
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

async fn next_event_for(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    workspace_id: &str,
    within: Duration,
) -> Option<Duration> {
    let started = std::time::Instant::now();
    let needle = format!("\"workspaceId\":\"{workspace_id}\"");
    while let Ok(Some(Ok(message))) =
        tokio::time::timeout(within.saturating_sub(started.elapsed()), socket.next()).await
    {
        if message.into_text().is_ok_and(|text| text.contains(&needle)) {
            return Some(started.elapsed());
        }
    }
    None
}

#[tokio::test]
async fn a_branch_switch_in_a_linked_worktree_reaches_websocket_clients() {
    let repo = repo_with_upstream();
    let linked_parent = tempfile::tempdir().expect("tempdir");
    let linked = linked_parent.path().join("linked");
    sh_git(
        repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            linked.to_str().expect("utf8"),
        ],
    );

    let host = Host::new(vec![workspace("linked", &linked)], "s3cret".into());
    let _watcher = start_watching(host.clone()).await.expect("watch");
    let addr = serve(host).await;
    let (mut socket, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=s3cret"))
            .await
            .expect("ws connect");
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Only the worktree's git dir (in the main repo) changes: no file in the worktree does.
    sh_git(&linked, &["switch", "-q", "-c", "other"]);

    assert!(
        next_event_for(&mut socket, "linked", Duration::from_secs(10))
            .await
            .is_some(),
        "no git:changed for a branch switch in a linked worktree"
    );
}

#[tokio::test]
async fn a_busy_workspace_does_not_hold_back_another() {
    let busy = repo_with_upstream();
    let quiet = repo_with_upstream();
    let host = Host::new(
        vec![
            workspace("busy", busy.path()),
            workspace("quiet", quiet.path()),
        ],
        "s3cret".into(),
    );
    let _watcher = start_watching(host.clone()).await.expect("watch");
    let addr = serve(host).await;
    let (mut socket, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=s3cret"))
            .await
            .expect("ws connect");
    tokio::time::sleep(Duration::from_millis(500)).await;

    // The busy workspace changes every 100 ms for 4 s, faster than the 300 ms debounce.
    let busy_path = busy.path().to_path_buf();
    let churn = tokio::spawn(async move {
        for i in 0..40 {
            std::fs::write(busy_path.join("churn.txt"), i.to_string()).expect("write");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::write(quiet.path().join("q.txt"), "q").expect("write");

    let waited = next_event_for(&mut socket, "quiet", Duration::from_secs(3)).await;
    churn.abort();
    assert!(
        waited.is_some(),
        "the quiet workspace's change was held back by the busy one"
    );
}

#[test]
fn a_zero_sweep_interval_is_refused() {
    assert!(sweep_interval(Some("0")).is_err());
    assert!(sweep_interval(Some("abc")).is_err());
    assert_eq!(
        sweep_interval(None).expect("default"),
        Duration::from_secs(300)
    );
    assert_eq!(
        sweep_interval(Some("30")).expect("30"),
        Duration::from_secs(30)
    );
}
