//! One-shot looks at a daemon socket (host-service's `daemon/probe.ts` and the helpers in
//! `DaemonSupervisor.ts`): a hello, a session list, and whether anything accepts at all.

use super::PROTOCOL;
use super::framing::encode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

pub use organon_host_client::pty_daemon::probe::{
    ATTEMPT, Attempt, FrameReader, Probe, hello, positive_pid, read_ack,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub pid: i64,
    pub cols: i64,
    pub rows: i64,
    pub alive: bool,
}

/// `probeDaemonHelloWithRetry`. By default it retries through refused connects: a daemon handing
/// over to its successor leaves a short gap with nothing bound. `stop_when_no_listener` ends at the
/// first refusal instead.
pub async fn hello_with_retry(
    socket: &Path,
    total: Duration,
    per_attempt: Option<Duration>,
    stop_when_no_listener: bool,
) -> Option<Probe> {
    let cap = per_attempt.unwrap_or(ATTEMPT);
    let deadline = Instant::now() + total;
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        if remaining.is_zero() {
            break;
        }
        let mut attempt = Attempt::default();
        if let Some(probe) = hello(socket, remaining.min(cap), &mut attempt).await {
            return Some(probe);
        }
        if stop_when_no_listener && attempt.no_listener {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

pub async fn is_connectable(socket: &Path, timeout: Duration) -> bool {
    matches!(
        tokio::time::timeout(timeout, UnixStream::connect(socket)).await,
        Ok(Ok(_))
    )
}

/// `listDaemonSessions`: None on any failure, which callers read as "unknown", unlike an empty
/// list.
pub async fn list_sessions(socket: &Path, timeout: Duration) -> Option<Vec<SessionInfo>> {
    let list = async {
        let mut stream = UnixStream::connect(socket).await.ok()?;
        let hello =
            json!({"type":"hello","protocols":[PROTOCOL],"clientVersion":"supervisor-list"});
        stream.write_all(&encode(&hello, &[])).await.ok()?;
        let (read, mut write) = stream.split();
        let mut frames = FrameReader::new(read);
        if frames.next().await?.message["type"] != "hello-ack" {
            return None;
        }
        write
            .write_all(&encode(&json!({"type":"list"}), &[]))
            .await
            .ok()?;
        loop {
            let message = frames.next().await?.message;
            match message["type"].as_str() {
                Some("list-reply") => {
                    return serde_json::from_value(message["sessions"].clone()).ok();
                }
                Some("error") => return None,
                _ => {}
            }
        }
    };
    tokio::time::timeout(timeout, list).await.ok().flatten()
}
