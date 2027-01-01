//! The daemon hello (host-service's `daemon/probe.ts`): connect, say hello, read the ack. The host
//! and `organon stop --terminals` both use it.

use super::PROTOCOL;
use super::framing::{Decoder, Frame, encode};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;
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

/// Frames read off one stream, one at a time.
pub struct FrameReader<R> {
    stream: R,
    decoder: Decoder,
    ready: VecDeque<Frame>,
    chunk: Vec<u8>,
}

impl<R: AsyncReadExt + Unpin> FrameReader<R> {
    pub fn new(stream: R) -> Self {
        Self {
            stream,
            decoder: Decoder::default(),
            ready: VecDeque::new(),
            chunk: vec![0; 64 * 1024],
        }
    }

    /// None at the end of the stream, on a read error or on a frame that does not decode.
    pub async fn next(&mut self) -> Option<Frame> {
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

pub fn positive_pid(value: &Value) -> Option<i32> {
    value
        .as_i64()
        .filter(|pid| *pid > 0)
        .and_then(|pid| i32::try_from(pid).ok())
}

pub fn read_ack(message: &Value) -> Option<Probe> {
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
