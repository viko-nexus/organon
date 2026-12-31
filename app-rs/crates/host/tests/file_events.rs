//! A client's `fs:watch` and `fs:watch-file` on `/events`: answered by this host with the
//! original's frames (6-4f-b); `/events` needs no original (7-7a).

use std::path::Path;
use std::time::Duration;

use axum::Router;
use futures_util::{SinkExt, StreamExt};
use organon_next_host::front_door::{FrontDoor, router};
use organon_next_host::procedures::Ctx;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

type Client =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn spawn(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

/// A host on a new database with these worktrees, and the bridge its own parts publish through.
async fn door(
    folder: &Path,
    worktrees: &[(&str, &str)],
) -> (String, organon_next_host::bridge::Bridge) {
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
    let db = db.to_string_lossy().into_owned();
    let ctx = Ctx::from_env(|name| (name == "HOST_DB_PATH").then(|| db.clone()));
    let door = FrontDoor::new("s3cret".into(), ctx, vec![]);
    let bridge = door.bridge().expect("a bridge");
    (spawn(router(door)).await, bridge)
}

async fn front_door(folder: &Path, worktrees: &[(&str, &str)]) -> String {
    door(folder, worktrees).await.0
}

async fn connect(addr: &str) -> Client {
    let url = format!("ws://{addr}/events?token=s3cret");
    let (socket, _) = tokio_tungstenite::connect_async(url)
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

/// The next message is this host's refusal of a watch on the workspace `marker`: nothing came
/// before it.
async fn nothing_before(client: &mut Client, marker: &str) {
    send(client, json!({ "type": "fs:watch", "workspaceId": marker })).await;
    let error = json!({ "type": "error", "message": format!("Workspace not found: {marker}") });
    assert_eq!(next_text(client).await, error.to_string());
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
async fn a_folder_watch_sends_its_events() {
    let (dir, root) = scratch();
    let gone = dir.path().join("gone").to_string_lossy().into_owned();
    let addr = front_door(dir.path(), &[("w", &root), ("gone", &gone)]).await;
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
    let addr = front_door(dir.path(), &[("w", &root)]).await;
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

/// The upgrade is refused as `wsAuth` refuses it.
async fn refused(url: String) {
    match tokio_tungstenite::connect_async(url).await {
        Err(tungstenite::Error::Http(response)) => {
            assert_eq!(response.status().as_u16(), 401);
            let body: Value = serde_json::from_slice(response.body().as_deref().unwrap()).unwrap();
            assert_eq!(body, json!({ "error": "Unauthorized" }));
        }
        other => panic!("not refused: {:?}", other.map(|_| ())),
    }
}

/// `/events` checks `wsAuth`'s secret, answers the watches, sends the broadcasts and drops the
/// rest (7-7a).
#[tokio::test]
async fn events_serves_the_watches_and_the_broadcasts() {
    let (dir, root) = scratch();
    let (addr, bridge) = door(dir.path(), &[("w", &root)]).await;
    refused(format!("ws://{addr}/events")).await;
    refused(format!("ws://{addr}/events?token=wrong!")).await;
    refused(format!("ws://{addr}/events?token=")).await;

    let (mut client, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=s3cret"))
            .await
            .expect("connected");
    client
        .send(tungstenite::Message::text("no taker"))
        .await
        .unwrap();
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

    let mut request = format!("ws://{addr}/events").into_client_request().unwrap();
    request
        .headers_mut()
        .insert("authorization", "Bearer s3cret".parse().unwrap());
    let (mut other, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("bearer");
    let git = json!({ "type": "git:changed", "workspaceId": "w" });
    let changed = organon_next_host::bridge::Message::GitChanged {
        workspace_id: "w".into(),
        paths: None,
    };
    bridge.publish(&[changed]).await.expect("told");
    for client in [&mut client, &mut other] {
        let next: Value = serde_json::from_str(&next_text(client).await).unwrap();
        assert_eq!(next, git);
    }
}

/// A `git:watch` over the limit gets the original's refusal, addressed to its workspace, so the
/// client drops the watch and asks again later.
#[tokio::test]
async fn a_git_watch_over_the_limit_is_refused() {
    let (dir, root) = scratch();
    let addr = front_door(dir.path(), &[("w", &root)]).await;
    let (mut client, _) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/events?token=s3cret"))
            .await
            .expect("connected");
    for n in 0..2000 {
        send(
            &mut client,
            json!({ "type": "git:watch", "workspaceId": format!("g{n}") }),
        )
        .await;
    }
    // A watch held already is no refusal.
    send(
        &mut client,
        json!({ "type": "git:watch", "workspaceId": "g0" }),
    )
    .await;
    send(
        &mut client,
        json!({ "type": "git:watch", "workspaceId": "over" }),
    )
    .await;
    let refusal = json!({
        "type": "error",
        "code": "git-watch-cap",
        "workspaceId": "over",
        "message": "Too many git watches for this client",
    });
    assert_eq!(next_text(&mut client).await, refusal.to_string());
}
