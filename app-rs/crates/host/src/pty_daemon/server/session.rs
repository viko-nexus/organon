//! One session: its replay ring and the tasks that move bytes between the PTY and the daemon.
//! Bytes stay bytes: output is never decoded.

use super::Daemon;
use super::colors::Colors;
use super::handlers::error;
use super::kill::TreeKiller;
use super::modes::Modes;
use super::spawn::Spawned;
use anyhow::Result;
use rustix::fd::OwnedFd;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::os::unix::process::ExitStatusExt;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::io::unix::AsyncFd;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::AbortHandle;

/// node-pty's `DESTROY_SOCKET_TIMEOUT_MS`: how long an exit waits for the last output.
const DRAIN_AFTER_EXIT: Duration = Duration::from_millis(200);
const READ_CHUNK: usize = 64 * 1024;

/// `SessionStore.appendOutput`: whole chunks, the oldest dropped while the total is over the cap
/// (so one chunk larger than the cap leaves the ring empty, as in Node).
#[derive(Default)]
pub struct Ring {
    chunks: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl Ring {
    pub fn push(&mut self, chunk: Vec<u8>, cap: usize) {
        self.bytes += chunk.len();
        self.chunks.push_back(chunk);
        while self.bytes > cap {
            let Some(head) = self.chunks.pop_front() else {
                break;
            };
            self.bytes -= head.len();
        }
    }

    pub fn snapshot(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bytes);
        for chunk in &self.chunks {
            out.extend_from_slice(chunk);
        }
        out
    }
}

pub struct Session {
    /// Tells a recycled id's new session from the old one whose exit is still on its way.
    pub serial: u64,
    pub pid: i32,
    pub cols: u16,
    pub rows: u16,
    pub exited: bool,
    pub ring: Ring,
    pub colors: Colors,
    pub modes: Modes,
    pub killer: TreeKiller,
    /// None once closed or exited: the PTY is released.
    pub pty: Option<Pty>,
}

/// Bytes for the PTY, and the connection that sent them.
pub type Input = (u64, Vec<u8>);

/// The PTY master and its tasks. Dropping it stops them, which closes the master.
pub struct Pty {
    pub master: Arc<AsyncFd<OwnedFd>>,
    pub input: mpsc::UnboundedSender<Input>,
    paused: watch::Sender<bool>,
    tasks: [AbortHandle; 2],
}

impl Pty {
    /// Stops reading the PTY (flow control): its buffer fills and the program blocks.
    pub fn pause(&self) {
        self.paused.send_replace(true);
    }

    pub fn resume(&self) {
        self.paused.send_replace(false);
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Starts the session's reader, writer and exit watcher.
// `register` is the unsafe replacement; an owned fd that is never swapped meets its contract.
#[expect(
    deprecated,
    reason = "AsyncFd::register is unsafe and this crate forbids unsafe code"
)]
pub fn start(
    daemon: &Arc<Daemon>,
    id: &str,
    serial: u64,
    spawned: Spawned,
    killer: &TreeKiller,
) -> Result<Pty> {
    let master = Arc::new(AsyncFd::new(spawned.master)?);
    let (ended, read_end) = oneshot::channel();
    let (paused, unpaused) = watch::channel(false);
    let reader = tokio::spawn(read(
        daemon.clone(),
        id.to_owned(),
        serial,
        master.clone(),
        (ended, unpaused),
    ));
    let (input, queue) = mpsc::unbounded_channel();
    let writer = tokio::spawn(write(daemon.clone(), id.to_owned(), master.clone(), queue));
    let (daemon, id) = (daemon.clone(), id.to_owned());
    let mut child = spawned.child;
    let alive = killer.alive.clone();
    tokio::spawn(async move {
        let status = child.wait().await;
        alive.store(false, Ordering::Relaxed);
        let _ = tokio::time::timeout(DRAIN_AFTER_EXIT, read_end).await;
        // node-pty: the exit code is 0 when a signal ended the shell, and the signal 0 otherwise.
        let (code, signal) = match status {
            Ok(status) => (
                status.code().unwrap_or(0).into(),
                status.signal().unwrap_or(0).into(),
            ),
            Err(_) => (Value::Null, Value::Null),
        };
        daemon.exited(&id, serial, code, signal);
    });
    Ok(Pty {
        master,
        input,
        paused,
        tasks: [reader.abort_handle(), writer.abort_handle()],
    })
}

async fn read(
    daemon: Arc<Daemon>,
    id: String,
    serial: u64,
    master: Arc<AsyncFd<OwnedFd>>,
    (_ended, mut unpaused): (oneshot::Sender<()>, watch::Receiver<bool>),
) {
    let mut chunk = vec![0; READ_CHUNK];
    loop {
        if unpaused.wait_for(|paused| !*paused).await.is_err() {
            return;
        }
        let Ok(mut ready) = master.readable().await else {
            return;
        };
        match ready
            .try_io(|fd| rustix::io::read(fd.get_ref(), &mut chunk[..]).map_err(io::Error::from))
        {
            Ok(Ok(0)) => return,
            Ok(Ok(n)) => daemon.output(&id, serial, chunk[..n].to_vec()),
            Ok(Err(error)) if error.kind() == ErrorKind::Interrupted => {}
            // EIO once the terminal side has closed.
            Ok(Err(_)) => return,
            Err(_would_block) => {}
        }
    }
}

/// A failed write is answered with EWRITE to the connection that sent the input, as
/// `handleInput` does; the rest of that input is dropped.
async fn write(
    daemon: Arc<Daemon>,
    id: String,
    master: Arc<AsyncFd<OwnedFd>>,
    mut queue: mpsc::UnboundedReceiver<Input>,
) {
    while let Some((conn, bytes)) = queue.recv().await {
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let Ok(mut ready) = master.writable().await else {
                return;
            };
            match ready.try_io(|fd| rustix::io::write(fd.get_ref(), rest).map_err(io::Error::from))
            {
                Ok(Ok(n)) => rest = &rest[n..],
                Ok(Err(error)) if error.kind() == ErrorKind::Interrupted => {}
                Ok(Err(problem)) => {
                    let reply = error(Some(&id), &problem.to_string(), "EWRITE");
                    daemon.lock().send(conn, &reply, &[]);
                    break;
                }
                Err(_would_block) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Ring;

    #[test]
    fn the_ring_drops_whole_oldest_chunks() {
        let mut ring = Ring::default();
        ring.push(b"abc".to_vec(), 5);
        ring.push(b"de".to_vec(), 5);
        assert_eq!(ring.snapshot(), b"abcde");
        ring.push(b"f".to_vec(), 5);
        assert_eq!(ring.snapshot(), b"def");
        ring.push(b"0123456".to_vec(), 5);
        assert_eq!(ring.snapshot(), b"");
    }
}
