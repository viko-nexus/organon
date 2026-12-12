//! Newline-delimited ACP JSON-RPC over a supervised local child process.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, oneshot};
use tokio::task::JoinHandle;

const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

type Reply = oneshot::Sender<Result<Value>>;

#[derive(Default)]
struct Pending {
    closed: bool,
    replies: HashMap<u64, Reply>,
    updates: Option<broadcast::Sender<Arc<Value>>>,
}

struct Wire {
    stdin: AsyncMutex<ChildStdin>,
    next_id: AtomicU64,
    pending: Mutex<Pending>,
}

impl Wire {
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn disconnect(&self) {
        let mut pending = self.pending();
        pending.closed = true;
        pending.updates.take();
        for (_, reply) in pending.replies.drain() {
            let _ = reply.send(Err(anyhow!("agent stdout closed")));
        }
    }

    async fn send(&self, frame: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&frame)?;
        if bytes.len() >= MAX_FRAME_BYTES {
            bail!("ACP frame exceeds size limit");
        }
        bytes.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        if self.pending().closed {
            bail!("agent stdout closed");
        }
        // Dropping a write future may leave a partial JSON line on the pipe.
        let mut guard = DisconnectOnDrop(Some(self));
        tokio::time::timeout(WRITE_TIMEOUT, stdin.write_all(&bytes))
            .await
            .context("ACP write timed out")?
            .context("write ACP frame")?;
        guard.0 = None;
        Ok(())
    }
}

struct DisconnectOnDrop<'a>(Option<&'a Wire>);

impl Drop for DisconnectOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(wire) = self.0 {
            wire.disconnect();
        }
    }
}

struct RequestGuard<'a> {
    wire: &'a Wire,
    id: u64,
}

impl Drop for RequestGuard<'_> {
    fn drop(&mut self) {
        self.wire.pending().replies.remove(&self.id);
    }
}

pub struct AcpStdio {
    child: Child,
    wire: Arc<Wire>,
    reader: JoinHandle<()>,
}

impl AcpStdio {
    pub fn spawn(command: &mut Command) -> Result<Self> {
        Self::spawn_inner(command, false)
    }

    pub(crate) fn spawn_interactive(command: &mut Command) -> Result<Self> {
        Self::spawn_inner(command, true)
    }

    fn spawn_inner(command: &mut Command, interactive: bool) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("start ACP child")?;
        let (updates, _) = broadcast::channel(32);
        let wire = Arc::new(Wire {
            stdin: AsyncMutex::new(child.stdin.take().context("missing ACP stdin")?),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(Pending {
                updates: Some(updates),
                ..Pending::default()
            }),
        });
        let mut stdout = BufReader::new(child.stdout.take().context("missing ACP stdout")?);
        let reader_wire = wire.clone();
        let reader = tokio::spawn(async move {
            let mut bytes = Vec::new();
            while let Ok(true) = read_frame(&mut stdout, &mut bytes).await {
                if bytes.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                let Ok(frame) = serde_json::from_slice::<Value>(&bytes) else {
                    break;
                };
                if dispatch(&reader_wire, frame, interactive).await.is_err() {
                    break;
                }
            }
            reader_wire.disconnect();
        });
        Ok(Self {
            child,
            wire,
            reader,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Value>> {
        self.wire
            .pending()
            .updates
            .as_ref()
            .map_or_else(|| broadcast::channel(1).1, broadcast::Sender::subscribe)
    }

    pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let id = self.wire.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.wire.pending();
            if pending.closed {
                bail!("agent stdout closed");
            }
            pending.replies.insert(id, tx);
        }
        let _guard = RequestGuard {
            wire: &self.wire,
            id,
        };
        self.wire
            .send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .await?;
        tokio::time::timeout(timeout, rx)
            .await
            .with_context(|| format!("{method}: ACP response timed out"))?
            .context("agent stdout closed")?
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<()> {
        self.wire
            .send(json!({"jsonrpc":"2.0", "method":method, "params":params}))
            .await
    }

    pub(crate) async fn answer_permission(&self, id: &Value, option: Option<&str>) -> Result<()> {
        let outcome = match option {
            Some(id) => json!({"outcome":"selected","optionId":id}),
            None => json!({"outcome":"cancelled"}),
        };
        self.wire
            .send(json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}))
            .await
    }

    pub async fn close(&mut self) -> Result<()> {
        self.wire.disconnect();
        self.reader.abort();
        if self.child.try_wait()?.is_none() {
            self.child.kill().await.context("stop ACP child")?;
        }
        Ok(())
    }
}

impl Drop for AcpStdio {
    fn drop(&mut self) {
        self.wire.disconnect();
        self.reader.abort();
    }
}

async fn read_frame(reader: &mut (impl AsyncBufRead + Unpin), frame: &mut Vec<u8>) -> Result<bool> {
    frame.clear();
    loop {
        let bytes = reader.fill_buf().await?;
        if bytes.is_empty() {
            return Ok(!frame.is_empty());
        }
        let newline = bytes.iter().position(|&byte| byte == b'\n');
        let len = newline.map_or(bytes.len(), |at| at + 1);
        if frame.len() + len > MAX_FRAME_BYTES {
            bail!("ACP frame exceeds size limit");
        }
        frame.extend_from_slice(&bytes[..len]);
        reader.consume(len);
        if newline.is_some() {
            return Ok(true);
        }
    }
}

async fn dispatch(wire: &Wire, frame: Value, interactive: bool) -> Result<()> {
    if frame["jsonrpc"] != "2.0" {
        bail!("invalid ACP frame version");
    }
    let id = frame.get("id");
    match (frame.get("method").and_then(Value::as_str), id) {
        (Some(method), Some(id)) if id.is_string() || id.is_number() => {
            if interactive
                && method == "session/request_permission"
                && wire
                    .pending()
                    .updates
                    .as_ref()
                    .is_some_and(|tx| tx.send(Arc::new(frame.clone())).is_ok())
            {
                return Ok(());
            }
            let response = if method == "session/request_permission" {
                json!({"jsonrpc":"2.0", "id":id, "result":{"outcome":{"outcome":"cancelled"}}})
            } else {
                json!({"jsonrpc":"2.0", "id":id, "error":{"code":-32601, "message":"Method not supported"}})
            };
            wire.send(response).await?;
        }
        (Some("session/request_permission"), None) => {}
        (Some(_), None) => {
            if let Some(updates) = &wire.pending().updates {
                let _ = updates.send(Arc::new(frame));
            }
        }
        (None, Some(id)) => {
            if let Some(id) = id.as_u64()
                && let Some(reply) = wire.pending().replies.remove(&id)
            {
                let result = match (frame.get("result"), frame.get("error")) {
                    (Some(value), None) => Ok(value.clone()),
                    (None, Some(error)) => Err(anyhow!(
                        "{}",
                        error["message"].as_str().unwrap_or("ACP request failed")
                    )),
                    _ => Err(anyhow!("invalid ACP response")),
                };
                let _ = reply.send(result);
            }
        }
        _ => {}
    }
    Ok(())
}
