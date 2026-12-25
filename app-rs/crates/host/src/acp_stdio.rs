//! Newline-delimited ACP JSON-RPC over a supervised local child process.

use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, oneshot, watch};
use tokio::task::JoinHandle;

const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// How much of a turn's stderr is kept, as Node's `STDERR_TAIL_CHARS`.
const STDERR_TAIL_CHARS: usize = 4000;
const STDERR_TAIL_BYTES: usize = 4 * STDERR_TAIL_CHARS;
/// How long a closed agent's last stderr lines get to arrive.
const STDERR_DRAIN: Duration = Duration::from_millis(250);
/// How long an agent gets to end by itself once its stdin closes, as Node's `CLOSE_GRACE_MS`.
const CLOSE_GRACE: Duration = Duration::from_secs(2);
/// How long what it started then gets, as Node's `EXIT_FLUSH_MS`: behind a translator it is the CLI
/// that saves the conversation.
const EXIT_GRACE: Duration = Duration::from_millis(500);

/// The process groups of the agents that run now.
static GROUPS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

fn groups() -> MutexGuard<'static, Option<HashSet<u32>>> {
    GROUPS.lock().unwrap_or_else(|error| error.into_inner())
}

/// Kills every agent still there as this host exits: one that still starts, or that was too busy
/// to be closed.
pub fn kill_agents() {
    for group in groups().take().unwrap_or_default() {
        crate::git_env::kill_group(group);
    }
}

#[cfg(test)]
pub(crate) fn is_listed(group: u32) -> bool {
    groups()
        .as_ref()
        .is_some_and(|groups| groups.contains(&group))
}

/// A one-shot agent run's process group, which `kill_agents` ends too while this is held.
pub(crate) struct OneShot(u32);

impl OneShot {
    pub(crate) fn new(group: u32) -> Self {
        groups().get_or_insert_default().insert(group);
        Self(group)
    }
}

impl Drop for OneShot {
    fn drop(&mut self) {
        if let Some(groups) = groups().as_mut() {
            groups.remove(&self.0);
        }
    }
}

/// An error the agent answered a request with, kept as Node's `AcpRpcError` keeps it: the code,
/// and the agent's message with its `data.details`.
#[derive(Debug)]
pub struct RpcError {
    pub code: Option<i64>,
    pub detail: String,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

impl std::error::Error for RpcError {}

type Reply = oneshot::Sender<Result<Value>>;

#[derive(Default)]
struct Pending {
    closed: bool,
    replies: HashMap<u64, Reply>,
    updates: Option<broadcast::Sender<Arc<Value>>>,
}

struct Wire {
    /// `None` once this client closed it, which tells the agent to end.
    stdin: AsyncMutex<Option<ChildStdin>>,
    next_id: AtomicU64,
    pending: Mutex<Pending>,
    interactive: AtomicBool,
    /// The agent's stdout reached its end: it exited or closed it, unlike a write we broke off.
    exited: AtomicBool,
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
        let stdin = stdin
            .as_mut()
            .filter(|_| !self.pending().closed)
            .context("agent stdout closed")?;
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
    /// The agent's own process group, until it is killed. It holds what the agent started too: a
    /// translator's agent CLI, and the commands that runs.
    group: Option<u32>,
    wire: Arc<Wire>,
    reader: JoinHandle<()>,
    /// What the agent printed to stderr since the turn began, last bytes only.
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_done: watch::Receiver<bool>,
    stderr_reader: JoinHandle<()>,
}

/// Sends requests to an agent another task owns. They fail once it is closed. It does not keep the
/// agent's pipes open.
#[derive(Clone)]
pub(crate) struct AcpCaller(Weak<Wire>);

#[cfg(test)]
impl AcpCaller {
    /// A caller whose agent is gone.
    pub(crate) fn closed() -> Self {
        Self(Weak::new())
    }
}

impl AcpCaller {
    pub(crate) async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        let wire = self.0.upgrade().context("agent stdout closed")?;
        let id = wire.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = wire.pending();
            if pending.closed {
                bail!("agent stdout closed");
            }
            pending.replies.insert(id, tx);
        }
        let _guard = RequestGuard { wire: &wire, id };
        wire.send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .await?;
        tokio::time::timeout(timeout, rx)
            .await
            .with_context(|| format!("{method}: ACP response timed out"))?
            .context("agent stdout closed")?
    }
}

impl AcpStdio {
    pub fn spawn(command: &mut Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .context("start ACP child")?;
        let (updates, _) = broadcast::channel(1024);
        let wire = Arc::new(Wire {
            stdin: AsyncMutex::new(Some(child.stdin.take().context("missing ACP stdin")?)),
            next_id: AtomicU64::new(1),
            interactive: AtomicBool::new(false),
            exited: AtomicBool::new(false),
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
                // A closing agent's last words are read, so that its pipe does not break.
                if bytes.iter().all(u8::is_ascii_whitespace) || reader_wire.pending().closed {
                    continue;
                }
                let Ok(frame) = serde_json::from_slice::<Value>(&bytes) else {
                    break;
                };
                if dispatch(&reader_wire, frame).await.is_err() {
                    break;
                }
            }
            reader_wire.exited.store(true, Ordering::Relaxed);
            reader_wire.disconnect();
        });
        let mut errors = child.stderr.take().context("missing ACP stderr")?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let (done, stderr_done) = watch::channel(false);
        let tail = stderr.clone();
        let stderr_reader = tokio::spawn(async move {
            let mut chunk = [0; 4096];
            while let Ok(read @ 1..) = errors.read(&mut chunk).await {
                let mut tail = tail.lock().unwrap_or_else(|error| error.into_inner());
                tail.extend_from_slice(&chunk[..read]);
                let over = tail.len().saturating_sub(STDERR_TAIL_BYTES);
                tail.drain(..over);
            }
            let _ = done.send(true);
        });
        let group = child.id();
        groups().get_or_insert_default().extend(group);
        Ok(Self {
            group,
            child,
            wire,
            reader,
            stderr,
            stderr_done,
            stderr_reader,
        })
    }

    /// The agent's process, while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Whether the agent's stdout ended: it exited or closed it. A write this client broke off
    /// also disconnects, but the agent did not exit then.
    pub fn exited(&self) -> bool {
        self.wire.exited.load(Ordering::Relaxed)
    }

    /// Starts a turn's stderr afresh, as Node's `turnStderr`.
    pub fn begin_turn_stderr(&self) {
        self.stderr
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }

    /// What the agent printed to stderr since the turn began, its last 4000 characters trimmed.
    pub async fn turn_stderr(&self) -> Option<String> {
        if self.exited() {
            let mut done = self.stderr_done.clone();
            let _ = tokio::time::timeout(STDERR_DRAIN, done.wait_for(|done| *done)).await;
        }
        let bytes = self
            .stderr
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let text = String::from_utf8_lossy(&bytes);
        let skip = text.chars().count().saturating_sub(STDERR_TAIL_CHARS);
        let tail: String = text.chars().skip(skip).collect();
        // The kept bytes can start inside a character.
        let tail = tail.trim_start_matches('\u{FFFD}').trim();
        (!tail.is_empty()).then(|| tail.to_owned())
    }

    pub(crate) fn enable_permissions(&self) {
        self.wire.interactive.store(true, Ordering::Relaxed);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Value>> {
        self.wire
            .pending()
            .updates
            .as_ref()
            .map_or_else(|| broadcast::channel(1).1, broadcast::Sender::subscribe)
    }

    pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        self.caller().request(method, params, timeout).await
    }

    pub(crate) fn caller(&self) -> AcpCaller {
        AcpCaller(Arc::downgrade(&self.wire))
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<()> {
        self.wire
            .send(json!({"jsonrpc":"2.0", "method":method, "params":params}))
            .await
    }

    /// Answers one of the agent's own requests.
    pub(crate) async fn respond(&self, id: &Value, result: Value) -> Result<()> {
        self.wire
            .send(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .await
    }

    /// Tells the agent that nobody will decide on its request.
    pub(crate) async fn dismiss(&self, request: &Value) -> Result<()> {
        let method = request["method"].as_str().unwrap_or_default();
        self.respond(&request["id"], undecided(method)).await
    }

    /// Closes the agent's stdin so that it saves its conversation and ends, then kills whatever
    /// its process group still runs.
    pub async fn close(&mut self) -> Result<()> {
        self.wire.disconnect();
        let ended = tokio::time::timeout(CLOSE_GRACE, async {
            self.wire.stdin.lock().await.take();
            self.child.wait().await
        })
        .await;
        if let (Ok(_), Some(group)) = (&ended, self.group) {
            let _ = tokio::time::timeout(EXIT_GRACE, async {
                while crate::git_env::group_runs(group).await {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
        }
        self.kill_group();
        self.reader.abort();
        self.stderr_reader.abort();
        if ended.is_err() {
            self.child.kill().await.context("stop ACP child")?;
        }
        Ok(())
    }

    fn kill_group(&mut self) {
        if let Some(group) = self.group.take() {
            if let Some(groups) = groups().as_mut() {
                groups.remove(&group);
            }
            crate::git_env::kill_group(group);
        }
    }
}

impl Drop for AcpStdio {
    fn drop(&mut self) {
        self.kill_group();
        self.wire.disconnect();
        self.reader.abort();
        self.stderr_reader.abort();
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

async fn dispatch(wire: &Wire, frame: Value) -> Result<()> {
    if frame["jsonrpc"] != "2.0" {
        bail!("invalid ACP frame version");
    }
    let id = frame.get("id");
    match (frame.get("method").and_then(Value::as_str), id) {
        (Some(method), Some(id)) if id.is_string() || id.is_number() => {
            if wire.interactive.load(Ordering::Relaxed)
                && asks_a_person(method)
                && wire
                    .pending()
                    .updates
                    .as_ref()
                    .is_some_and(|tx| tx.send(Arc::new(frame.clone())).is_ok())
            {
                return Ok(());
            }
            let response = if asks_a_person(method) {
                json!({"jsonrpc":"2.0", "id":id, "result":undecided(method)})
            } else {
                json!({"jsonrpc":"2.0", "id":id, "error":{"code":-32601, "message":"Method not supported"}})
            };
            wire.send(response).await?;
        }
        (Some(method), None) if asks_a_person(method) => {}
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
                    (None, Some(error)) => Err(rpc_error(error).into()),
                    _ => Err(anyhow!("invalid ACP response")),
                };
                let _ = reply.send(result);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Requests that only a person can answer.
pub(crate) fn asks_a_person(method: &str) -> bool {
    matches!(method, "session/request_permission" | "elicitation/create")
}

/// The answer to such a request when nobody decides.
pub(crate) fn undecided(method: &str) -> Value {
    if method == "elicitation/create" {
        json!({"action":"cancel"})
    } else {
        json!({"outcome":{"outcome":"cancelled"}})
    }
}

fn rpc_error(error: &Value) -> RpcError {
    let message = error["message"].as_str().unwrap_or("ACP request failed");
    // codex-acp says "Internal error" and puts the reason, such as a usage limit, in `data.message`.
    let given = |key: &str| {
        error["data"][key]
            .as_str()
            .filter(|text| !text.trim().is_empty() && *text != message)
    };
    let detail = match given("details").or_else(|| given("message")) {
        Some(details) => format!("{message}: {details}"),
        None => message.to_owned(),
    };
    RpcError {
        code: error["code"].as_i64(),
        detail,
    }
}
