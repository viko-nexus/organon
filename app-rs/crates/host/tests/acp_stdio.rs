use std::time::Duration;

use organon_next_host::acp_stdio::AcpStdio;
use serde_json::json;
use tokio::process::Command;

const WAIT: Duration = Duration::from_secs(2);

#[tokio::test]
async fn two_turns_use_one_child_and_cancel_permission_without_granting_it() {
    let mut command = Command::new("/bin/sh");
    command.args([
        "-eu",
        "-c",
        r#"
read -r init
case "$init" in *'"method":"initialize"'*) ;; *) exit 1 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r new
case "$new" in *'"method":"session/new"'*) ;; *) exit 2 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"one-session"}}'
read -r first
case "$first" in *'"method":"session/prompt"'*'"sessionId":"one-session"'*) ;; *) exit 3 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","method":"session/request_permission","id":"approval-1","params":{}}'
read -r permission
case "$permission" in *'"id":"approval-1"'*'"outcome":"cancelled"'*) ;; *) exit 4 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"one-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"first"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
read -r second
case "$second" in *'"method":"session/prompt"'*'"sessionId":"one-session"'*) ;; *) exit 5 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"one-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"second"}}}}'
read -r cancel
case "$cancel" in *'"method":"session/cancel"'*'"sessionId":"one-session"'*) ;; *) exit 6 ;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":4,"result":{"stopReason":"cancelled"}}'
read -r unused || true
"#,
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    let mut notifications = client.subscribe();
    assert_eq!(
        client
            .request("initialize", json!({ "protocolVersion": 1 }), WAIT)
            .await
            .unwrap()["protocolVersion"],
        1
    );
    let session = client
        .request(
            "session/new",
            json!({ "cwd": "/tmp", "mcpServers": [] }),
            WAIT,
        )
        .await
        .unwrap();
    let id = &session["sessionId"];
    let first = client
        .request(
            "session/prompt",
            json!({ "sessionId": id, "prompt": [] }),
            WAIT,
        )
        .await
        .unwrap();
    assert_eq!(first["stopReason"], "end_turn");
    assert_eq!(
        notifications.recv().await.unwrap()["params"]["update"]["content"]["text"],
        "first"
    );
    let (second, ()) = tokio::join!(
        client.request(
            "session/prompt",
            json!({ "sessionId": id, "prompt": [] }),
            WAIT
        ),
        async {
            let event = tokio::time::timeout(WAIT, notifications.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(event["params"]["update"]["content"]["text"], "second");
            client
                .notify("session/cancel", json!({ "sessionId": id }))
                .await
                .unwrap();
        },
    );
    assert_eq!(second.unwrap()["stopReason"], "cancelled");
    client.close().await.unwrap();
}

#[tokio::test]
async fn peer_exit_releases_a_pending_request() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "read -r request; exit 9"]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    let result = client.request("initialize", json!({}), WAIT).await;
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("agent stdout closed")
    );
    client.close().await.unwrap();
}

#[tokio::test]
async fn peer_exit_closes_the_update_stream() {
    use tokio::sync::broadcast::error::RecvError;
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "read -r request; exit 9"]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    let mut updates = client.subscribe();
    assert!(client.request("initialize", json!({}), WAIT).await.is_err());
    assert!(matches!(
        tokio::time::timeout(Duration::from_millis(100), updates.recv()).await,
        Ok(Err(RecvError::Closed))
    ));
    client.close().await.unwrap();
}

#[tokio::test]
async fn cancelling_a_blocked_write_breaks_the_connection() {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", r#"read -r request; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{}}'; IFS= read -r -n 1 byte; printf '%s\n' '{"jsonrpc":"2.0","method":"fixture/reading"}'; exec /bin/sleep 30"#]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    let mut updates = client.subscribe();
    client.request("initialize", json!({}), WAIT).await.unwrap();
    {
        let write = client.notify(
            "fixture/oversized_pipe_write",
            json!({"text": "a".repeat(1024 * 1024)}),
        );
        tokio::pin!(write);
        tokio::select! {
            result = &mut write => panic!("write unexpectedly completed: {result:?}"),
            result = tokio::time::timeout(WAIT, updates.recv()) => { assert_eq!(result.unwrap().unwrap()["method"], "fixture/reading"); }
        }
    }
    let error = client
        .request("session/new", json!({}), Duration::from_millis(100))
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "agent stdout closed");
    client.close().await.unwrap();
}
