//! A client's `git:watch` on `/events`, from a changed file to the status read after it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use futures_util::{SinkExt, StreamExt};
use organon_next_host::front_door::{FrontDoor, router};
use organon_next_host::procedures::Ctx;
use organon_next_host::trpc::{Outcome, Output, decode_stream};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folders");
    std::fs::write(path, text).expect("write");
}

async fn spawn(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

/// A host on a new database with these worktrees, and what its bridge is told.
async fn front_door(
    folder: &Path,
    worktrees: &[(&str, &Path)],
) -> (String, UnboundedReceiver<Value>) {
    let db = folder.join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    let mut conn = rusqlite::Connection::open(&db).expect("database");
    organon_next_host::migrate::migrate(&db, &migrations, None, 1).expect("migrated");
    let row = conn.transaction().expect("transaction");
    for (id, path) in worktrees {
        row.execute(
            "insert into workspaces (id, name, type, branch, worktree_path, created_at, updated_at)
             values (?1, ?1, 'local', 'main', ?2, 1, 1)",
            (id, path.to_str()),
        )
        .expect("workspace");
    }
    row.commit().expect("commit");
    let db = db.to_string_lossy().into_owned();
    let ctx = Ctx::from_env(|name| (name == "HOST_DB_PATH").then(|| db.clone()));
    let door = FrontDoor::new("s3cret".into(), ctx, vec![]);
    let addr = spawn(router(door)).await;
    let messages = listen(&addr).await;
    (addr, messages)
}

async fn connect(addr: &str) -> Socket {
    let url = format!("ws://{addr}/events?token=s3cret");
    tokio_tungstenite::connect_async(url)
        .await
        .expect("connected")
        .0
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The `gitChanged` messages the bridge was told, from the `git:changed` broadcasts a client
/// with no watch of its own hears.
async fn listen(addr: &str) -> UnboundedReceiver<Value> {
    let mut socket = connect(addr).await;
    let (told, messages) = unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = socket.next().await {
            let event = message
                .to_text()
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(t).ok());
            if let Some(event) = event.filter(|e| e["type"] == "git:changed") {
                let message = json!({ "kind": "gitChanged", "workspaceId": event["workspaceId"],
                                      "paths": event["paths"] });
                let _ = told.send(message);
            }
        }
    });
    // The upgrade subscribes the client after it answers.
    tokio::time::sleep(Duration::from_millis(100)).await;
    messages
}

async fn status(addr: &str, id: &str) -> Value {
    let response = reqwest::Client::new()
        .post(format!("http://{addr}/trpc/git.getStatus?batch=1"))
        .header("trpc-accept", "application/jsonl")
        .header("content-type", "application/json")
        .bearer_auth("s3cret")
        .body(json!({ "0": { "json": { "workspaceId": id } } }).to_string())
        .send()
        .await
        .expect("sent");
    let text = response.text().await.expect("text");
    match decode_stream(&text).expect("decoded").into_iter().next() {
        Some(Outcome::Result(Output::Value { json, .. })) => json,
        other => panic!("no status: {other:?}"),
    }
}

/// Waits for the workspace's changes until none came for a while, and returns the files they
/// named: `None` once any file may have changed.
async fn changed(messages: &mut UnboundedReceiver<Value>, id: &str) -> Option<Vec<String>> {
    let mut wait = Duration::from_secs(10);
    let mut files = Some(Vec::new());
    while let Ok(Some(message)) = tokio::time::timeout(wait, messages.recv()).await {
        if (message["kind"].as_str(), message["workspaceId"].as_str())
            == (Some("gitChanged"), Some(id))
        {
            wait = Duration::from_millis(600);
            let named = message["paths"].as_array();
            let named = named.map(|paths| paths.iter().filter_map(|p| p.as_str()));
            files = files.zip(named).map(|(mut files, named)| {
                files.extend(named.map(str::to_owned));
                files
            });
        }
    }
    assert!(wait < Duration::from_secs(10), "{id} never changed");
    files
}

#[tokio::test]
async fn a_watched_worktree_answers_as_one_read_in_full() {
    let folder = tempfile::tempdir().expect("folder");
    let here = std::fs::canonicalize(folder.path()).expect("real path");
    let (main, linked): (PathBuf, PathBuf) = (here.join("main"), here.join("linked"));
    std::fs::create_dir(&main).expect("folder");
    git(&main, &["init", "-q", "-b", "main"]);
    for name in ["a.txt", "b.txt", "app/[id]/page.txt", "app/i/page.txt"] {
        write(&main, name, "one\ntwo\nthree\nfour\n");
    }
    write(&main, ".gitignore", "out/\n*.log\n");
    git(&main, &["add", "."]);
    git(&main, &["commit", "-q", "-m", "one"]);
    git(&main, &["worktree", "add", "-q", "-b", "side", "../linked"]);
    write(&linked, "logs/a.log", "a\n");
    write(&linked, "out/built.txt", "1\n");
    write(&linked, "nested/in.txt", "in\n");
    git(&linked.join("nested"), &["init", "-q"]);
    git(&linked.join("nested"), &["add", "."]);
    git(&linked.join("nested"), &["commit", "-q", "-m", "in"]);

    // The same worktree twice: the second is never watched, so each read of it is a full walk.
    let worktrees = [("watched", linked.as_path()), ("full", linked.as_path())];
    let (addr, mut messages) = front_door(&here, &worktrees).await;
    let (mut watching, mut heard) = connect(&addr).await.split();
    let watch = json!({ "type": "git:watch", "workspaceId": "watched" });
    let watch = tokio_tungstenite::tungstenite::Message::text(watch.to_string());
    watching.send(watch).await.expect("sent");
    // Read what the watching client is sent, so it never falls behind.
    let reading = tokio::spawn(async move { while heard.next().await.is_some() {} });
    assert_eq!(
        changed(&mut messages, "watched").await,
        None,
        "at the start"
    );

    let remove = |name: &str| std::fs::remove_file(linked.join(name)).expect("removed");
    let steps: [(&str, &dyn Fn(), bool); 9] = [
        (
            "edit",
            &|| write(&linked, "app/[id]/page.txt", "one\n2\n"),
            true,
        ),
        (
            "new files",
            &|| {
                write(&linked, "new/deep/c.txt", "c\n");
                // So far its folder held ignored files only.
                write(&linked, "logs/note.txt", "n\n");
            },
            true,
        ),
        (
            "beside files that never show",
            &|| {
                write(&linked, "nested/in.txt", "more\n");
                write(&linked, "out/built.txt", "2\n");
                write(&linked, "e.txt", "e\n");
            },
            true,
        ),
        ("gone again", &|| remove("e.txt"), true),
        (
            "rename",
            &|| {
                std::fs::rename(linked.join("a.txt"), linked.join("z.txt")).expect("renamed");
            },
            true,
        ),
        (
            "tracked in an ignored folder",
            &|| {
                git(&linked, &["add", "-f", "out/built.txt"]);
                write(&linked, "out/built.txt", "3\n4\n");
            },
            false,
        ),
        ("rules", &|| write(&linked, ".gitignore", "new/\n"), false),
        ("staged", &|| git(&linked, &["add", "app"]), false),
        (
            "branch",
            &|| git(&linked, &["switch", "-q", "-c", "other"]),
            false,
        ),
    ];
    let mut last = status(&addr, "watched").await;
    for (step, change, named) in steps {
        change();
        let files = changed(&mut messages, "watched").await;
        assert_eq!(files.is_some(), named, "{step}: {files:?}");
        let quiet = |file: &String| file.starts_with("nested/") || file.ends_with(".log");
        assert!(!files.iter().flatten().any(quiet), "{step}: {files:?}");
        let found = status(&addr, "watched").await;
        assert_eq!(found, status(&addr, "full").await, "{step}");
        assert_ne!(found, last, "{step}");
        last = found;
        // Reading is no change: a client that reads again on each one would never stop.
        let told = tokio::time::timeout(Duration::from_millis(1_200), messages.recv()).await;
        assert!(told.is_err(), "{step}: {told:?}");
    }

    // With its watch gone, a change is told to nobody and still read.
    reading.abort();
    drop(watching);
    tokio::time::sleep(Duration::from_millis(200)).await;
    while messages.try_recv().is_ok() {}
    write(&linked, "b.txt", "changed\n");
    let told = tokio::time::timeout(Duration::from_millis(1_500), messages.recv()).await;
    assert!(told.is_err(), "{told:?}");
    assert_eq!(status(&addr, "watched").await, status(&addr, "full").await);
}
