//! A client's `fs:watch` and `fs:watch-file` on `/events` with `ORGANON_NEXT_FILE_EVENTS=1`:
//! answered by this host with the original's frames; every other message still reaches the
//! original (6-4f-b).

use std::path::Path;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use organon_next_host::front_door::{FrontDoor, router};
use organon_next_host::procedures::Ctx;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite;

type Client =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn spawn(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

/// A front door on a new database with these worktrees, before an original whose `/events`
/// sends back every message it gets.
async fn front_door(folder: &Path, worktrees: &[(&str, &str)], flag: bool) -> String {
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
            (id, path),
        )
        .expect("workspace");
    }
    row.commit().expect("commit");
    let original = Router::new().route(
        "/events",
        get(|ws: WebSocketUpgrade| async move {
            ws.on_upgrade(|mut socket| async move {
                while let Some(Ok(Message::Text(text))) = socket.recv().await {
                    let _ = socket.send(Message::Text(text)).await;
                }
            })
        }),
    );
    let upstream = spawn(original).await;
    let db = db.to_string_lossy().into_owned();
    let ctx = Ctx::from_env(|name| match name {
        "HOST_DB_PATH" => Some(db.clone()),
        "ORGANON_NEXT_FILE_EVENTS" if flag => Some("1".into()),
        _ => None,
    });
    let door = FrontDoor::new(format!("http://{upstream}"), "s3cret".into(), ctx, vec![]);
    spawn(router(door)).await
}

async fn connect(addr: &str) -> Client {
    let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/events"))
        .await
        .expect("connected");
    socket
}

async fn send(client: &mut Client, message: Value) {
    let text = message.to_string();
    client.send(tungstenite::Message::text(text)).await.unwrap();
}

async fn next_text(client: &mut Client) -> String {
    let message = tokio::time::timeout(Duration::from_secs(5), client.next()).await;
    match message.expect("in time") {
        Some(Ok(tungstenite::Message::Text(text))) => text.as_str().to_owned(),
        other => panic!("no message: {other:?}"),
    }
}

/// The next message is the original's echo of `marker`: nothing came before it.
async fn nothing_before(client: &mut Client, marker: &str) {
    client
        .send(tungstenite::Message::text(marker))
        .await
        .unwrap();
    assert_eq!(next_text(client).await, marker);
}

/// Writes `file` until a frame names it; FSEvents may miss what happens just after a start.
async fn written_and_seen(client: &mut Client, file: &str) -> Value {
    for n in 0..25 {
        std::fs::write(file, n.to_string()).unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(300);
        while let Ok(Some(Ok(tungstenite::Message::Text(text)))) =
            tokio::time::timeout_at(deadline, client.next()).await
        {
            let frame: Value = serde_json::from_str(&text).unwrap();
            let events = frame["events"].as_array().cloned().unwrap_or_default();
            if events.iter().any(|e| e["absolutePath"] == file) {
                return frame;
            }
        }
    }
    panic!("{file} never seen");
}

/// Reads what is still coming, until a while passes with nothing.
async fn drain(client: &mut Client) {
    while let Ok(Some(_)) = tokio::time::timeout(Duration::from_millis(300), client.next()).await {}
}

fn scratch() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    std::fs::create_dir(&root).unwrap();
    (dir, root.to_string_lossy().into_owned())
}

#[tokio::test]
async fn flag_off_leaves_fs_watches_to_the_original() {
    let (dir, root) = scratch();
    let addr = front_door(dir.path(), &[("w", &root)], false).await;
    let mut client = connect(&addr).await;
    let watch = json!({ "type": "fs:watch", "workspaceId": "w" }).to_string();
    client
        .send(tungstenite::Message::text(watch.clone()))
        .await
        .unwrap();
    assert_eq!(next_text(&mut client).await, watch);
}

#[tokio::test]
async fn a_folder_watch_sends_its_events_and_the_original_the_rest() {
    let (dir, root) = scratch();
    let gone = dir.path().join("gone").to_string_lossy().into_owned();
    let addr = front_door(dir.path(), &[("w", &root), ("gone", &gone)], true).await;
    let mut client = connect(&addr).await;

    send(
        &mut client,
        json!({ "type": "fs:watch", "workspaceId": "w" }),
    )
    .await;
    let overflow = json!({
        "type": "fs:events",
        "workspaceId": "w",
        "events": [{ "kind": "overflow", "absolutePath": root, "isDirectory": true }],
    });
    assert_eq!(next_text(&mut client).await, overflow.to_string());
    send(
        &mut client,
        json!({ "type": "fs:watch", "workspaceId": "w" }),
    )
    .await;
    nothing_before(&mut client, "once per workspace").await;
    let file = format!("{root}/a.txt");
    let frame = written_and_seen(&mut client, &file).await;
    assert_eq!(
        (frame["type"].clone(), frame["workspaceId"].clone()),
        (json!("fs:events"), json!("w"))
    );
    drain(&mut client).await;

    send(
        &mut client,
        json!({ "type": "fs:watch", "workspaceId": "nope" }),
    )
    .await;
    let error = json!({ "type": "error", "message": "Workspace not found: nope" });
    assert_eq!(next_text(&mut client).await, error.to_string());
    send(
        &mut client,
        json!({ "type": "fs:watch", "workspaceId": "gone" }),
    )
    .await;
    let error = json!({ "type": "error", "message": format!("Cannot watch path: path does not exist: {gone}") });
    assert_eq!(next_text(&mut client).await, error.to_string());
    send(&mut client, json!({ "type": "fs:watch", "workspaceId": 7 })).await;
    send(
        &mut client,
        json!({ "type": "fs:watch-file", "workspaceId": "w" }),
    )
    .await;
    nothing_before(&mut client, "malformed ones are dropped").await;

    send(
        &mut client,
        json!({ "type": "fs:unwatch", "workspaceId": "w" }),
    )
    .await;
    nothing_before(&mut client, "unwatched").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::write(&file, "after").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    nothing_before(&mut client, "no more events").await;

    drop(client);
    let mut again = connect(&addr).await;
    send(
        &mut again,
        json!({ "type": "fs:watch", "workspaceId": "w" }),
    )
    .await;
    written_and_seen(&mut again, &format!("{root}/b.txt")).await;
}

#[tokio::test]
async fn a_file_watch_is_checked_limited_and_only_where_the_folder_watch_is_blind() {
    let (dir, root) = scratch();
    let addr = front_door(dir.path(), &[("w", &root)], true).await;
    let mut client = connect(&addr).await;
    let watch_file =
        |path: &str| json!({ "type": "fs:watch-file", "workspaceId": "w", "absolutePath": path });
    let inside =
        json!({ "type": "error", "message": "watch-file path must be inside the workspace" });
    for path in [
        format!("{root}/../outside"),
        format!("{root}x/a"),
        "relative".to_owned(),
        root.clone(),
    ] {
        send(&mut client, watch_file(&path)).await;
        assert_eq!(next_text(&mut client).await, inside.to_string(), "{path}");
    }
    let missing = json!({ "type": "fs:watch-file", "workspaceId": "nope", "absolutePath": "/a" });
    send(&mut client, missing).await;
    let error = json!({ "type": "error", "message": "Workspace not found: nope" });
    assert_eq!(next_text(&mut client).await, error.to_string());

    // No folder watch: the file needs its own, and it reports one event per frame.
    std::fs::create_dir(format!("{root}/.git")).unwrap();
    let pruned = format!("{root}/.git/config");
    std::fs::write(&pruned, "").unwrap();
    send(&mut client, watch_file(&pruned)).await;
    let frame = written_and_seen(&mut client, &pruned).await;
    let update = json!({
        "type": "fs:events",
        "workspaceId": "w",
        "events": [{ "kind": "update", "absolutePath": pruned, "isDirectory": false }],
    });
    assert_eq!(frame, update);
    drain(&mut client).await;
    send(
        &mut client,
        json!({ "type": "fs:unwatch-file", "workspaceId": "w", "absolutePath": pruned }),
    )
    .await;
    nothing_before(&mut client, "unwatched").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::write(&pruned, "after").unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    nothing_before(&mut client, "no more events").await;

    for n in 0..256 {
        send(&mut client, watch_file(&format!("{root}/.git/missing/{n}"))).await;
    }
    send(&mut client, watch_file(&format!("{root}/.git/missing/0"))).await;
    nothing_before(&mut client, "256 watches, one already held").await;
    send(&mut client, watch_file(&format!("{root}/one-more"))).await;
    let error = json!({ "type": "error", "message": "Too many file watches for this client" });
    assert_eq!(next_text(&mut client).await, error.to_string());
}
