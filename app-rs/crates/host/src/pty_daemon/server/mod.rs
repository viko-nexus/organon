//! The pty daemon in Rust (phase 28): `organon-next-host pty-daemon --socket=… --buffer-bytes=…`
//! speaks the Node daemon's protocol v2 (`app/packages/pty-daemon`), so the host's client works
//! against either. Not here yet (28-3, 28-4): mode snapshots, colour queries, tree kill, flow
//! control, the trustd probe and the upgrade handoff.

mod conn;
mod handlers;
mod session;
mod spawn;

pub use spawn::{EXEC_COMMAND, exec_child};

use super::expected_version;
use super::framing::encode;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use session::Session;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::net::UnixListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

/// `SessionStore`'s default replay ring.
const DEFAULT_BUFFER_BYTES: usize = 64 * 1024;
/// `DEFAULT_OUTBOUND_BUFFER_CAP_BYTES`: a peer this far behind is cut off.
const OUTBOUND_CAP: usize = 8 * 1024 * 1024;
/// How long a refused peer has to read its error before its socket is dropped.
const FLUSH: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Debug, PartialEq)]
pub struct Options {
    pub socket: PathBuf,
    pub buffer_bytes: usize,
}

/// `main.ts`'s `parseArgs`.
pub fn parse_args(args: &[String]) -> Result<Options> {
    let mut socket = None;
    let mut buffer_bytes = DEFAULT_BUFFER_BYTES;
    for arg in args {
        if let Some(path) = arg.strip_prefix("--socket=") {
            socket = Some(PathBuf::from(path));
        } else if let Some(raw) = arg.strip_prefix("--buffer-bytes=") {
            buffer_bytes = raw.parse().ok().filter(|n| *n > 0).with_context(|| {
                format!("--buffer-bytes must be a positive integer, got: {raw}")
            })?;
        }
    }
    let socket = socket.context("--socket=PATH is required")?;
    Ok(Options {
        socket,
        buffer_bytes,
    })
}

struct Conn {
    out: mpsc::UnboundedSender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
    subscriptions: HashSet<String>,
    reader: AbortHandle,
    writer: AbortHandle,
}

impl Conn {
    /// False once the peer is too far behind (`writeMessage`'s cap); the caller drops it.
    fn send(&self, frame: Vec<u8>) -> bool {
        let queued = self.queued.fetch_add(frame.len(), Ordering::Relaxed) + frame.len();
        queued <= OUTBOUND_CAP && self.out.send(frame).is_ok()
    }
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    conns: HashMap<u64, Conn>,
    next: u64,
}

impl State {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// `flush`: the peer gets what was queued if it reads within `FLUSH`, then the socket closes.
    fn drop_conn(&mut self, id: u64, flush: bool) {
        if let Some(conn) = self.conns.remove(&id) {
            conn.reader.abort();
            if flush {
                tokio::spawn(async move {
                    tokio::time::sleep(FLUSH).await;
                    conn.writer.abort();
                });
            } else {
                conn.writer.abort();
            }
        }
    }

    fn send(&mut self, conn: u64, message: &Value, payload: &[u8]) {
        let sent = self
            .conns
            .get(&conn)
            .is_none_or(|c| c.send(encode(message, payload)));
        if !sent {
            self.drop_conn(conn, false);
        }
    }

    /// To every connection subscribed to `session`; `unsubscribe` ends those subscriptions.
    fn broadcast(&mut self, session: &str, message: &Value, payload: &[u8], unsubscribe: bool) {
        let frame = encode(message, payload);
        let mut behind = Vec::new();
        for (id, conn) in &mut self.conns {
            let subscribed = if unsubscribe {
                conn.subscriptions.remove(session)
            } else {
                conn.subscriptions.contains(session)
            };
            if subscribed && !conn.send(frame.clone()) {
                behind.push(*id);
            }
        }
        for id in behind {
            self.drop_conn(id, false);
        }
    }
}

struct Daemon {
    version: String,
    buffer_cap: usize,
    state: Mutex<State>,
}

impl Daemon {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// SIGTERM or SIGINT: every shell is killed, as the Node daemon's `close()` does.
    fn shutdown(&self) {
        let mut state = self.lock();
        for id in state.conns.keys().copied().collect::<Vec<_>>() {
            state.drop_conn(id, false);
        }
        for session in state.sessions.values_mut() {
            super::process_tree::signal_pid(session.pid, rustix::process::Signal::KILL);
            session.pty = None;
        }
    }
}

/// `Server.listen`: a stale socket file goes first, and the socket is the owner's only.
fn listen(path: &Path) -> Result<UnixListener> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            bail!("cannot remove the old socket {}: {error}", path.display())
        }
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub async fn run(options: Options) -> Result<()> {
    let version = std::env::var("ORGANON_PTY_DAEMON_VERSION")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| expected_version().to_owned());
    let listener = listen(&options.socket)?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let host = rustix::system::uname();
    eprintln!(
        "[pty-daemon] listening on {} (v{version}, host={})",
        options.socket.display(),
        host.nodename().to_string_lossy()
    );
    let daemon = Arc::new(Daemon {
        version,
        buffer_cap: options.buffer_bytes,
        state: Mutex::default(),
    });
    let received = loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => conn::serve(&daemon, stream),
                Err(error) => {
                    eprintln!("[pty-daemon] accept failed: {error}");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            },
            _ = terminate.recv() => break "SIGTERM",
            _ = interrupt.recv() => break "SIGINT",
        }
    };
    eprintln!("[pty-daemon] received {received}, shutting down");
    daemon.shutdown();
    let _ = std::fs::remove_file(&options.socket);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_arguments_match_the_node_daemon() {
        assert_eq!(
            parse_args(&args(&["--socket=/x/d.sock", "--buffer-bytes=524288"])).unwrap(),
            Options {
                socket: "/x/d.sock".into(),
                buffer_bytes: 524_288
            }
        );
        assert_eq!(
            parse_args(&args(&["--socket=/x/d.sock"]))
                .unwrap()
                .buffer_bytes,
            DEFAULT_BUFFER_BYTES
        );
        assert!(parse_args(&args(&[])).is_err());
        let error = parse_args(&args(&["--socket=/x", "--buffer-bytes=0"])).unwrap_err();
        assert_eq!(
            error.to_string(),
            "--buffer-bytes must be a positive integer, got: 0"
        );
    }
}
