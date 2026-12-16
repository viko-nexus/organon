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
    // The write was broken off here; the agent itself is still running.
    assert!(!client.exited());
    client.close().await.unwrap();
}

#[tokio::test]
async fn an_error_answer_keeps_its_code_and_details_and_the_turn_keeps_stderr() {
    use organon_next_host::acp_stdio::RpcError;
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        r#"echo 'before the turn' >&2; read -r request; echo 'not signed in' >&2; sleep 0.1
printf '%s\n' '{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required","data":{"details":"run agy"}}}'
read -r _ || true"#,
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    client.begin_turn_stderr();
    let error = client
        .request("session/prompt", json!({}), WAIT)
        .await
        .unwrap_err();
    let rpc = error.downcast_ref::<RpcError>().unwrap();
    assert_eq!(rpc.code, Some(-32000));
    assert_eq!(error.to_string(), "Authentication required: run agy");
    assert_eq!(client.turn_stderr().await.as_deref(), Some("not signed in"));
    assert!(!client.exited());
    client.close().await.unwrap();
}

#[tokio::test]
async fn an_exited_agent_leaves_its_last_words() {
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        "read -r request; printf 'fatal: %s\\n' boom >&2; exit 3",
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    client.begin_turn_stderr();
    assert!(
        client
            .request("session/prompt", json!({}), WAIT)
            .await
            .is_err()
    );
    assert!(client.exited());
    assert_eq!(client.turn_stderr().await.as_deref(), Some("fatal: boom"));
    client.close().await.unwrap();
}

#[tokio::test]
async fn a_turn_keeps_the_last_4000_characters_of_stderr() {
    let mut command = Command::new("/bin/sh");
    // 18000 bytes of a 3-byte character: the kept bytes start inside one.
    command.args([
        "-c",
        r#"read -r request; i=0; while [ $i -lt 60 ]; do printf '%0100d' 0 | sed 's/0/€/g' >&2; i=$((i+1)); done; exit 1"#,
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    client.begin_turn_stderr();
    assert!(
        client
            .request("session/prompt", json!({}), WAIT)
            .await
            .is_err()
    );
    assert_eq!(client.turn_stderr().await, Some("€".repeat(4000)));
    client.close().await.unwrap();
}

#[tokio::test]
async fn an_error_answer_gives_the_reason_codex_puts_in_its_data() {
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        r#"read -r _; printf '%s\n' '{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"Internal error","data":{"message":"You have hit your usage limit."}}}'; read -r _ || true"#,
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    let error = client
        .request("session/prompt", json!({}), WAIT)
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Internal error: You have hit your usage limit."
    );
    client.close().await.unwrap();
}

/// Closing ends what the agent started too: a translator's CLI would otherwise work on alone. An
/// agent that ends by itself first gets to save its conversation.
#[tokio::test]
async fn closing_lets_the_agent_save_and_ends_what_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new("/bin/sh");
    command.current_dir(dir.path()).args([
        "-c",
        "sleep 60 & echo $! > child\n(while [ ! -e state ]; do sleep 0.05; done; sleep 0.1; echo saved > cli) &\nread -r init\nprintf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'\nread -r end\necho saved > state",
    ]);
    let mut client = AcpStdio::spawn(&mut command).unwrap();
    client.request("initialize", json!({}), WAIT).await.unwrap();
    client.close().await.unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap_or_default();
    assert_eq!(read("state").trim(), "saved");
    assert_eq!(
        read("cli").trim(),
        "saved",
        "the CLI behind a translator saves last"
    );
    let child = read("child");
    let alive = || {
        std::process::Command::new("/bin/kill")
            .args(["-0", child.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    for _ in 0..50 {
        if !alive() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the agent's own child still runs");
}
