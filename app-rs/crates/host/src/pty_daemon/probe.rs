//! One-shot looks at a daemon socket (host-service's `daemon/probe.ts` and the helpers in
//! `DaemonSupervisor.ts`): a hello, a session list, and whether anything accepts at all.

use super::PROTOCOL;
use super::framing::{Decoder, Frame, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// `VERSION_PROBE_TIMEOUT_MS`: one attempt's cap unless a caller raises it.
pub const ATTEMPT: Duration = Duration::from_millis(1_500);

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub version: String,
    pub pid: Option<i32>,
    pub trustd_healthy: Option<bool>,
}

/// How a failed attempt failed. `no_listener`: the connect was refused or the path is missing,
/// so nothing holds it. Neither: most likely a connect that never finished, which is how a
/// flooded but live daemon looks.
#[derive(Default)]
pub struct Attempt {
    pub connected: bool,
    pub no_listener: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub pid: i64,
    pub cols: i64,
    pub rows: i64,
    pub alive: bool,
}

/// Frames read off one stream, one at a time.
pub(super) struct FrameReader<R> {
    stream: R,
    decoder: Decoder,
    ready: VecDeque<Frame>,
    chunk: Vec<u8>,
}

impl<R: AsyncReadExt + Unpin> FrameReader<R> {
    pub(super) fn new(stream: R) -> Self {
        Self {
            stream,
            decoder: Decoder::default(),
            ready: VecDeque::new(),
            chunk: vec![0; 64 * 1024],
        }
    }

    /// None at the end of the stream, on a read error or on a frame that does not decode.
    pub(super) async fn next(&mut self) -> Option<Frame> {
        loop {
            if let Some(frame) = self.ready.pop_front() {
                return Some(frame);
            }
            let read = self.stream.read(&mut self.chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            self.decoder.push(&self.chunk[..read]);
            self.ready.extend(self.decoder.drain().ok()?);
        }
    }
}

pub(super) fn positive_pid(value: &Value) -> Option<i32> {
    value
        .as_i64()
        .filter(|pid| *pid > 0)
        .and_then(|pid| i32::try_from(pid).ok())
}

pub(super) fn read_ack(message: &Value) -> Option<Probe> {
    if message["type"] != "hello-ack" {
        return None;
    }
    let version = message["daemonVersion"]
        .as_str()
        .filter(|v| !v.is_empty())?;
    Some(Probe {
        version: version.to_owned(),
        pid: positive_pid(&message["daemonPid"]),
        trustd_healthy: message["trustdHealthy"].as_bool(),
    })
}

/// `probeDaemonHello`: connect, say hello, read the first frame.
pub async fn hello(socket: &Path, timeout: Duration, attempt: &mut Attempt) -> Option<Probe> {
    let probe = async {
        let mut stream = match UnixStream::connect(socket).await {
            Ok(stream) => stream,
            Err(error) => {
                if !attempt.connected
                    && matches!(
                        error.kind(),
                        ErrorKind::ConnectionRefused | ErrorKind::NotFound
                    )
                {
                    attempt.no_listener = true;
                }
                return None;
            }
        };
        attempt.connected = true;
        let hello =
            json!({"type":"hello","protocols":[PROTOCOL],"clientVersion":"supervisor-probe"});
        stream.write_all(&encode(&hello, &[])).await.ok()?;
        let frame = FrameReader::new(&mut stream).next().await?;
        read_ack(&frame.message)
    };
    tokio::time::timeout(timeout, probe).await.ok().flatten()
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
