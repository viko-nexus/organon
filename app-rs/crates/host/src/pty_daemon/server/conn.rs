//! One client connection: frames in, dispatched in order; replies and session events out through
//! a queue, so a slow reader never blocks the daemon.

use super::handlers::{dispatch, error};
use super::{Conn, Daemon};
use crate::pty_daemon::framing::Decoder;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

pub fn serve(daemon: &Arc<Daemon>, stream: UnixStream) {
    let (mut read, mut write) = stream.into_split();
    let (out, mut queue) = mpsc::unbounded_channel::<Vec<u8>>();
    let queued = Arc::new(AtomicUsize::new(0));
    let mut state = daemon.lock();
    let id = state.next();
    let sent = queued.clone();
    let drains = Arc::downgrade(daemon);
    let writer = tokio::spawn(async move {
        while let Some(frame) = queue.recv().await {
            if write.write_all(&frame).await.is_err() {
                return;
            }
            // Node resumes on 'drain': everything queued reached the kernel.
            if sent.fetch_sub(frame.len(), Ordering::Relaxed) == frame.len()
                && let Some(daemon) = drains.upgrade()
            {
                daemon.lock().drained(id);
            }
        }
    });
    let daemon_ = daemon.clone();
    let reader = tokio::spawn(async move {
        let daemon = daemon_;
        let mut decoder = Decoder::default();
        let mut chunk = vec![0; 64 * 1024];
        let mut greeted = false;
        loop {
            let n = match read.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            decoder.push(&chunk[..n]);
            let frames = match decoder.drain() {
                Ok(frames) => frames,
                Err(problem) => {
                    let mut state = daemon.lock();
                    state.send(id, &error(None, &problem.to_string(), "EPROTO"), &[]);
                    state.drop_conn(id, true);
                    return;
                }
            };
            for frame in frames {
                if !dispatch(&daemon, id, &mut greeted, &frame.message, frame.payload) {
                    daemon.lock().drop_conn(id, true);
                    return;
                }
            }
        }
        daemon.lock().drop_conn(id, false);
    });
    state.conns.insert(
        id,
        Conn {
            out,
            queued,
            subscriptions: Default::default(),
            paused: Default::default(),
            pause_timer: None,
            reader: reader.abort_handle(),
            writer: writer.abort_handle(),
        },
    );
}
