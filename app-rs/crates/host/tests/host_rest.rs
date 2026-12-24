//! 6-5b, `ORGANON_NEXT_HOST_REST=1`: `git.getStatus` answers the refusals it gave back to the
//! original, with the original's errors. Without the flag they still go there.

use std::path::Path;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::any;
use organon_next_host::front_door::{FrontDoor, router};
use organon_next_host::procedures::Ctx;
use organon_next_host::trpc::{Outcome, decode_stream};
use serde_json::{Value, json};

async fn spawn(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await;
    let listener = listener.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await });
    addr.to_string()
}

/// A front door on a new database with a plain folder, gone and odd worktrees,
/// before an original that fails every call it gets.
async fn front_door(folder: &Path, rest: bool) -> String {
    let db = folder.join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    organon_next_host::migrate::migrate(&db, &migrations, None, 1).expect("migrated");
    let plain = folder.join("plain");
    std::fs::create_dir(&plain).expect("folder");
    std::fs::create_dir(folder.join("locked")).expect("folder");
    std::fs::write(folder.join("file.txt"), "a file").expect("file");
    let conn = rusqlite::Connection::open(&db).expect("database");
    for (id, branch, path) in [
        ("plain", None, plain),
        ("gone", Some("main"), folder.join("gone")),
        ("plain-gone", None, folder.join("plain-gone")),
        ("blank", Some("main"), "".into()),
        ("locked", Some("main"), folder.join("locked")),
        ("file", Some("main"), folder.join("file.txt")),
    ] {
        conn.execute(
            "insert into workspaces (id, name, type, branch, worktree_path, created_at, updated_at)
             values (?1, ?1, 'local', ?2, ?3, 1, 1)",
            (id, branch, path.to_str()),
        )
        .expect("workspace");
    }
    let original = Router::new().route(
        "/trpc/{*paths}",
        any(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
    );
    let upstream = spawn(original).await;
    let db = db.to_string_lossy().into_owned();
    let ctx = Ctx::from_env(|name| match name {
        "HOST_DB_PATH" => Some(db.clone()),
        "ORGANON_NEXT_HOST_REST" => rest.then(|| "1".to_owned()),
        _ => None,
    });
    let door = FrontDoor::new(format!("http://{upstream}"), "s3cret".into(), ctx, vec![]);
    spawn(router(door)).await
}

/// The error a `git.getStatus` call answers with: (code, message).
async fn refusal(addr: &str, input: Value) -> (String, String) {
    let text = reqwest::Client::new()
        .post(format!("http://{addr}/trpc/git.getStatus?batch=1"))
        .header("trpc-accept", "application/jsonl")
        .header("content-type", "application/json")
        .bearer_auth("s3cret")
        .body(json!({ "0": input }).to_string())
        .send()
        .await
        .expect("sent")
        .text()
        .await
        .expect("text");
    match decode_stream(&text).expect("decoded").into_iter().next() {
        Some(Outcome::Error(shape, _)) => (
            shape["data"]["code"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            shape["message"].as_str().unwrap_or_default().to_owned(),
        ),
        other => panic!("not an error: {other:?}"),
    }
}

/// zod 4.6.6's messages for `git.getStatus`'s input, printed by `safeParse` on its schema.
fn zod(issues: &str) -> String {
    let issues: Value = serde_json::from_str(issues).expect("json");
    serde_json::to_string_pretty(&issues).expect("text")
}

#[tokio::test]
async fn refusals_are_answered_as_the_original_words_them() {
    let folder = tempfile::tempdir().expect("folder");
    let addr = front_door(folder.path(), true).await;
    let ask = |id: &str| json!({ "json": { "workspaceId": id } });
    let not_found = ("NOT_FOUND".to_owned(), "Workspace not found".to_owned());
    assert_eq!(refusal(&addr, ask("no-such")).await, not_found);
    assert_eq!(refusal(&addr, ask("blank")).await, not_found);
    let gone = "Worktree no longer exists on disk".to_owned();
    assert_eq!(
        refusal(&addr, ask("gone")).await,
        ("NOT_FOUND".into(), gone.clone())
    );
    // The worktree's own check comes before the plain folder's.
    assert_eq!(
        refusal(&addr, ask("plain-gone")).await,
        ("NOT_FOUND".into(), gone)
    );
    assert_eq!(
        refusal(&addr, ask("plain")).await,
        (
            "PRECONDITION_FAILED".into(),
            "This folder is not a git repository.".into()
        )
    );

    // A folder this host may not read, as `getPathState` finds it.
    use std::os::unix::fs::PermissionsExt;
    let locked = folder.path().join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let answer = refusal(&addr, ask("locked")).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert_eq!(answer.0, "FORBIDDEN");
    assert!(
        answer.1.starts_with(&format!(
            "Organon does not have permission to read {}.",
            locked.display()
        )),
        "{}",
        answer.1
    );
    // A worktree that is a file is git's to fail on, in the original.
    let (code, message) = refusal(&addr, ask("file")).await;
    assert_eq!(code, "INTERNAL_SERVER_ERROR");
    assert!(message.contains("original host-service"), "{message}");

    let type_issue = |path: &str, received: &str| {
        format!(
            r#"{{"expected":"string","code":"invalid_type","path":["{path}"],"message":"Invalid input: expected string, received {received}"}}"#
        )
    };
    let priority = r#"{"code":"invalid_value","values":["foreground","background"],"path":["priority"],"message":"Invalid option: expected one of \"foreground\"|\"background\""}"#;
    let bad = |message: String| ("BAD_REQUEST".to_owned(), message);
    // Byte for byte as zod prints it: `JSON.stringify(issues, null, 2)`.
    let printed = "[\n  {\n    \"expected\": \"string\",\n    \"code\": \"invalid_type\",\n    \"path\": [\n      \"workspaceId\"\n    ],\n    \"message\": \"Invalid input: expected string, received undefined\"\n  }\n]";
    assert_eq!(
        refusal(&addr, json!({ "json": {} })).await,
        bad(printed.into())
    );
    for (input, issues) in [
        (json!({}), format!("[{}]", type_issue("workspaceId", "undefined"))),
        (json!({ "workspaceId": 3 }), format!("[{}]", type_issue("workspaceId", "number"))),
        (
            json!({ "workspaceId": "plain", "baseBranch": null }),
            format!("[{}]", type_issue("baseBranch", "null")),
        ),
        (json!({ "workspaceId": "plain", "priority": "soon" }), format!("[{priority}]")),
        (
            json!({ "workspaceId": 1, "baseBranch": 2, "priority": "x" }),
            format!(
                "[{},{},{priority}]",
                type_issue("workspaceId", "number"),
                type_issue("baseBranch", "number")
            ),
        ),
        (
            json!("x"),
            r#"[{"expected":"object","code":"invalid_type","path":[],"message":"Invalid input: expected object, received string"}]"#.to_owned(),
        ),
    ] {
        let input = json!({ "json": input });
        assert_eq!(refusal(&addr, input).await, bad(zod(&issues)));
    }
}

#[tokio::test]
async fn without_the_flag_the_refusals_still_go_to_the_original() {
    let folder = tempfile::tempdir().expect("folder");
    let addr = front_door(folder.path(), false).await;
    for input in [
        json!({ "workspaceId": "plain" }),
        json!({ "workspaceId": "no-such" }),
        json!({ "workspaceId": "gone" }),
        json!({}),
    ] {
        let (code, message) = refusal(&addr, json!({ "json": input })).await;
        assert_eq!(code, "INTERNAL_SERVER_ERROR");
        assert!(message.contains("original host-service"), "{message}");
    }
}
