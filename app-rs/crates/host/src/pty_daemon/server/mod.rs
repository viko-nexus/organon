//! The pty daemon in Rust (phase 28): `organon-next-host pty-daemon --socket=… --buffer-bytes=…`
//! speaks the Node daemon's protocol v2 (`app/packages/pty-daemon`), so the host's client works
//! against either. Not here yet (28-4): the upgrade handoff.

mod colors;
mod conn;
mod flow;
mod handlers;
mod kill;
mod modes;
mod session;
mod spawn;

pub(crate) use spawn::spawn_lock;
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
use std::time::Duration;
use tokio::net::UnixListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

/// `SessionStore`'s default replay ring.
const DEFAULT_BUFFER_BYTES: usize = 64 * 1024;
/// How long a refused peer has to read its error before its socket is dropped.
const FLUSH: Duration = Duration::from_secs(1);
/// `drainPendingKills` at shutdown.
const DRAIN_KILLS: Duration = Duration::from_secs(2);

/// The outbound limits (`ServerOptions`); the flags exist so tests can make them small.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// `outboundBufferCap`: a peer this far behind is cut off.
    pub cap: usize,
    /// `outboundPauseThreshold`: a peer this far behind pauses the shells it is sent.
    pub pause: usize,
    /// `pausedConnTimeoutMs`: a peer that holds shells paused this long is cut off.
    pub paused_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cap: 8 * 1024 * 1024,
            pause: 1024 * 1024,
            paused_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Options {
    pub socket: PathBuf,
    pub buffer_bytes: usize,
    pub limits: Limits,
}

fn positive(flag: &str, raw: &str) -> Result<usize> {
    raw.parse()
        .ok()
        .filter(|n| *n > 0)
        .with_context(|| format!("--{flag} must be a positive integer, got: {raw}"))
}

/// `main.ts`'s `parseArgs`.
pub fn parse_args(args: &[String]) -> Result<Options> {
    let mut socket = None;
    let mut buffer_bytes = DEFAULT_BUFFER_BYTES;
    let mut limits = Limits::default();
    for arg in args {
        let Some((flag, raw)) = arg.strip_prefix("--").and_then(|a| a.split_once('=')) else {
            continue;
        };
        match flag {
            "socket" => socket = Some(PathBuf::from(raw)),
            "buffer-bytes" => buffer_bytes = positive(flag, raw)?,
            "outbound-buffer-cap" => limits.cap = positive(flag, raw)?,
            "outbound-pause-threshold" => limits.pause = positive(flag, raw)?,
            "paused-conn-timeout-ms" => {
                limits.paused_timeout = Duration::from_millis(positive(flag, raw)? as u64);
            }
            _ => {}
        }
    }
    let socket = socket.context("--socket=PATH is required")?;
    Ok(Options {
        socket,
        buffer_bytes,
        limits,
    })
}

struct Conn {
    out: mpsc::UnboundedSender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
    subscriptions: HashSet<String>,
    /// Sessions whose shells wait because this peer is behind.
    paused: HashSet<String>,
    pause_timer: Option<AbortHandle>,
    reader: AbortHandle,
    writer: AbortHandle,
}

impl Conn {
    /// False once the peer is too far behind (`writeMessage`'s cap); the caller drops it.
    fn send(&self, frame: Vec<u8>, cap: usize) -> bool {
        let queued = self.queued.fetch_add(frame.len(), Ordering::Relaxed) + frame.len();
        queued <= cap && self.out.send(frame).is_ok()
    }

    fn queued(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    conns: HashMap<u64, Conn>,
    next: u64,
    limits: Limits,
    buffer_cap: usize,
    /// None until the probe answered: hello-ack then leaves the field out.
    trustd_healthy: Option<bool>,
    /// Kill escalations still running; shutdown waits for them.
    kills: Vec<tokio::task::JoinHandle<()>>,
}

impl State {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// `flush`: the peer gets what was queued if it reads within `FLUSH`, then the socket closes.
    /// Shells it held paused go on.
    fn drop_conn(&mut self, id: u64, flush: bool) {
        if let Some(conn) = self.conns.remove(&id) {
            conn.reader.abort();
            if let Some(timer) = &conn.pause_timer {
                timer.abort();
            }
            self.resume(&conn.paused);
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
            .is_none_or(|c| c.send(encode(message, payload), self.limits.cap));
        if !sent {
            self.drop_conn(conn, false);
        }
    }

    /// The exit to every subscriber, ending their subscriptions; nothing of it stays paused.
    fn broadcast_exit(&mut self, session: &str, message: &Value) {
        let frame = encode(message, &[]);
        let mut behind = Vec::new();
        for (id, conn) in &mut self.conns {
            if conn.subscriptions.remove(session) && !conn.send(frame.clone(), self.limits.cap) {
                behind.push(*id);
            }
            conn.paused.remove(session);
            if conn.paused.is_empty()
                && let Some(timer) = conn.pause_timer.take()
            {
                timer.abort();
            }
        }
        for id in behind {
            self.drop_conn(id, false);
        }
    }

    fn keep_kill(&mut self, chain: Option<tokio::task::JoinHandle<()>>) {
        self.kills.retain(|k| !k.is_finished());
        self.kills.extend(chain);
    }
}

struct Daemon {
    version: String,
    state: Mutex<State>,
}

impl Daemon {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// SIGTERM or SIGINT: every shell's tree is killed, as the Node daemon's `close()` does, and
    /// escalations still running get a moment to finish.
    async fn shutdown(&self) {
        let kills = {
            let mut state = self.lock();
            for id in state.conns.keys().copied().collect::<Vec<_>>() {
                state.drop_conn(id, false);
            }
            // One `ps` for every shell, not one each.
            let table = if state.sessions.is_empty() {
                Vec::new()
            } else {
                kill::table_now()
            };
            for session in state.sessions.values_mut() {
                session
                    .killer
                    .kill_in(Some(rustix::process::Signal::KILL), &table);
                session.pty = None;
            }
            std::mem::take(&mut state.kills)
        };
        let _ = tokio::time::timeout(DRAIN_KILLS, futures_util::future::join_all(kills)).await;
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
        state: Mutex::new(State {
            limits: options.limits,
            buffer_cap: options.buffer_bytes,
            ..State::default()
        }),
    });
    // Probed after the socket is up, as in Node, so a slow `security` delays no connection.
    let probe = daemon.clone();
    tokio::spawn(async move {
        let healthy = crate::pty_daemon::trustd::healthy().await;
        probe.lock().trustd_healthy = Some(healthy);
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
    daemon.shutdown().await;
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
                buffer_bytes: 524_288,
                limits: Limits::default(),
            }
        );
        let small = parse_args(&args(&[
            "--socket=/x",
            "--outbound-buffer-cap=4194304",
            "--outbound-pause-threshold=65536",
            "--paused-conn-timeout-ms=500",
        ]))
        .unwrap();
        assert_eq!(
            small.limits,
            Limits {
                cap: 4_194_304,
                pause: 65_536,
                paused_timeout: Duration::from_millis(500),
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
