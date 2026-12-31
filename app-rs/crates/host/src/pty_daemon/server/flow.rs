//! Flow control (`Server.wireSession`, `resumePausedSessions`, `armPauseTimer`): a peer that
//! falls behind pauses the shells it is sent, so the kernel's PTY buffer fills and the program
//! blocks on its writes, instead of the daemon buffering without end. The peer's drain resumes
//! them; a peer that never drains is cut off after `pausedConnTimeoutMs`, which resumes them too.

use super::{Daemon, State};
use crate::pty_daemon::framing::encode;
use serde_json::json;
use std::collections::HashSet;
use std::sync::Arc;

impl State {
    /// Output to the session's subscribers, after the ring and the mode tracker saw it.
    pub(super) fn deliver(&mut self, daemon: &Arc<Daemon>, id: &str, bytes: Vec<u8>) {
        let State {
            sessions,
            conns,
            limits,
            buffer_cap,
            ..
        } = self;
        let Some(session) = sessions.get_mut(id) else {
            return;
        };
        session.modes.feed(&bytes);
        let frame = encode(&json!({"type": "output", "id": id}), &bytes);
        session.ring.push(bytes, *buffer_cap);
        let (mut behind, mut congested) = (Vec::new(), Vec::new());
        for (conn_id, conn) in conns.iter_mut() {
            if !conn.subscriptions.contains(id) {
                continue;
            }
            if !conn.send(frame.clone(), limits.cap) {
                behind.push(*conn_id);
            } else if conn.queued() > limits.pause {
                conn.paused.insert(id.to_owned());
                congested.push(*conn_id);
            }
        }
        if !congested.is_empty()
            && let Some(pty) = &session.pty
        {
            pty.pause();
        }
        for conn in congested {
            self.arm_pause_timer(daemon, conn);
        }
        for conn in behind {
            self.drop_conn(conn, false);
        }
    }

    /// Resumes each of `ids` that no other peer still holds paused.
    pub(super) fn resume(&mut self, ids: &HashSet<String>) {
        for id in ids {
            let held = self.conns.values().any(|c| c.paused.contains(id));
            if let Some(pty) = self
                .sessions
                .get(id)
                .filter(|s| !held && !s.exited)
                .and_then(|s| s.pty.as_ref())
            {
                pty.resume();
            }
        }
    }

    /// The peer read everything queued for it.
    pub(super) fn drained(&mut self, conn: u64) {
        let Some(c) = self.conns.get_mut(&conn) else {
            return;
        };
        if let Some(timer) = c.pause_timer.take() {
            timer.abort();
        }
        let paused = std::mem::take(&mut c.paused);
        self.resume(&paused);
    }

    /// One deadline per congestion episode, cleared when the peer drains or holds nothing.
    fn arm_pause_timer(&mut self, daemon: &Arc<Daemon>, conn: u64) {
        let timeout = self.limits.paused_timeout;
        let Some(c) = self
            .conns
            .get_mut(&conn)
            .filter(|c| c.pause_timer.is_none())
        else {
            return;
        };
        let daemon = daemon.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(timeout).await;
            let mut state = daemon.lock();
            let Some(c) = state.conns.get_mut(&conn) else {
                return;
            };
            c.pause_timer = None;
            if c.paused.is_empty() {
                return;
            }
            eprintln!(
                "[pty-daemon] subscriber stopped reading for {}ms while holding {} session(s) paused; disconnecting it",
                timeout.as_millis(),
                c.paused.len()
            );
            state.drop_conn(conn, false);
        });
        c.pause_timer = Some(timer.abort_handle());
    }
}
