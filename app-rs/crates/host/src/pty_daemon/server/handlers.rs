//! The requests (`handlers.ts` and `Server.dispatch`), with the Node daemon's replies, error
//! codes and messages.

use super::Daemon;
use super::session::{self, Session};
use super::spawn::{self, Meta};
use crate::pty_daemon::PROTOCOL;
use crate::pty_daemon::process_tree::signal_pid;
use rustix::process::Signal;
use rustix::termios::{Winsize, tcsetwinsize};
use serde_json::{Value, json};
use std::sync::Arc;

pub fn error(id: Option<&str>, message: &str, code: &str) -> Value {
    let mut error = json!({"type": "error"});
    if let Some(id) = id {
        error["id"] = id.into();
    }
    error["message"] = message.into();
    error["code"] = code.into();
    error
}

/// Handles one frame from connection `conn`. False: the connection is to close.
pub fn dispatch(
    daemon: &Arc<Daemon>,
    conn: u64,
    greeted: &mut bool,
    message: &Value,
    payload: Option<Vec<u8>>,
) -> bool {
    let kind = message["type"].as_str().unwrap_or_default();
    if !*greeted {
        let reply = hello(daemon, kind, message);
        let ok = reply["type"] == "hello-ack";
        daemon.lock().send(conn, &reply, &[]);
        *greeted = ok;
        return ok;
    }
    let id = message["id"].as_str().unwrap_or_default();
    let reply = match kind {
        "hello" => Some(error(None, "duplicate hello", "EPROTO")),
        "open" => Some(daemon.open(id, &message["meta"])),
        "input" => daemon.input(conn, id, payload.unwrap_or_default()),
        // shortcut: colour queries are not answered yet; 28-3 adds them.
        "colors" => None,
        "resize" => daemon.resize(id, &message["cols"], &message["rows"]),
        "close" => Some(daemon.close(id, message["signal"].as_str())),
        "list" => Some(daemon.list()),
        "subscribe" => {
            daemon.subscribe(
                conn,
                id,
                message["replay"] == true,
                message["modeSnapshot"] == true,
            );
            None
        }
        "unsubscribe" => {
            if let Some(c) = daemon.lock().conns.get_mut(&conn) {
                c.subscriptions.remove(id);
            }
            None
        }
        // shortcut: no handoff yet (28-4); a supervisor that asks keeps this daemon.
        "prepare-upgrade" => Some(json!({
            "type": "upgrade-prepared",
            "result": {"ok": false, "reason": "this daemon cannot hand off yet"},
        })),
        other => Some(error(None, &format!("unknown op: {other}"), "EPROTO")),
    };
    if let Some(reply) = reply {
        daemon.lock().send(conn, &reply, &[]);
    }
    true
}

fn hello(daemon: &Daemon, kind: &str, message: &Value) -> Value {
    if kind != "hello" {
        return error(None, "expected hello", "EPROTO");
    }
    let offered = message["protocols"]
        .as_array()
        .is_some_and(|all| all.iter().any(|v| v.as_u64() == Some(PROTOCOL)));
    if !offered {
        let text = format!("no compatible protocol; daemon supports {PROTOCOL}");
        return error(None, &text, "EVERSION");
    }
    // No trustdHealthy until the probe lands (28-3): absent means unknown, false would respawn.
    json!({
        "type": "hello-ack",
        "protocol": PROTOCOL,
        "daemonVersion": daemon.version,
        "daemonPid": std::process::id(),
        "supportsModeSnapshots": false,
        "supportsColorQueries": false,
    })
}

fn signal(name: Option<&str>) -> Option<Signal> {
    match name.unwrap_or("SIGHUP") {
        "SIGHUP" => Some(Signal::HUP),
        "SIGINT" => Some(Signal::INT),
        "SIGTERM" => Some(Signal::TERM),
        "SIGKILL" => Some(Signal::KILL),
        _ => None,
    }
}

impl Daemon {
    /// A live id is refused; an exited one is recycled. The state stays locked while the shell
    /// starts, as the Node daemon's single thread is busy while node-pty forks.
    fn open(self: &Arc<Self>, id: &str, meta: &Value) -> Value {
        let mut state = self.lock();
        match state.sessions.get(id) {
            Some(existing) if !existing.exited => {
                let text = format!("session already exists: {id}");
                return error(Some(id), &text, "EEXIST");
            }
            Some(_) => {
                state.sessions.remove(id);
            }
            None => {}
        }
        let spawned = Meta::parse(meta).and_then(|meta| Ok((spawn::spawn(&meta)?, meta)));
        let (spawned, meta) = match spawned {
            Ok(spawned) => spawned,
            Err(problem) => return error(Some(id), &format!("{problem:#}"), "ESPAWN"),
        };
        let pid = spawned.pid;
        let serial = state.next();
        let pty = match session::start(self, id, serial, spawned) {
            Ok(pty) => pty,
            Err(problem) => {
                signal_pid(pid, Signal::KILL);
                return error(Some(id), &format!("{problem:#}"), "ESPAWN");
            }
        };
        state.sessions.insert(
            id.to_owned(),
            Session {
                serial,
                pid,
                cols: meta.cols,
                rows: meta.rows,
                exited: false,
                ring: Default::default(),
                pty: Some(pty),
            },
        );
        json!({"type": "open-ok", "id": id, "pid": pid})
    }

    fn input(&self, conn: u64, id: &str, bytes: Vec<u8>) -> Option<Value> {
        let state = self.lock();
        let Some(session) = state.sessions.get(id) else {
            return Some(error(Some(id), &format!("unknown session: {id}"), "ENOENT"));
        };
        match &session.pty {
            Some(pty) if !session.exited => {
                if !bytes.is_empty() {
                    let _ = pty.input.send((conn, bytes));
                }
                None
            }
            _ => Some(error(Some(id), &format!("session exited: {id}"), "EEXITED")),
        }
    }

    fn resize(&self, id: &str, cols: &Value, rows: &Value) -> Option<Value> {
        let mut state = self.lock();
        let Some(session) = state.sessions.get_mut(id) else {
            return Some(error(Some(id), &format!("unknown session: {id}"), "ENOENT"));
        };
        let Some(pty) = session.pty.as_ref().filter(|_| !session.exited) else {
            return Some(error(Some(id), &format!("session exited: {id}"), "EEXITED"));
        };
        let size =
            spawn::dimension("cols", cols).and_then(|c| Ok((c, spawn::dimension("rows", rows)?)));
        let resized = size.and_then(|(cols, rows)| {
            let size = Winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            tcsetwinsize(pty.master.get_ref(), size)?;
            Ok((cols, rows))
        });
        match resized {
            Ok((cols, rows)) => {
                (session.cols, session.rows) = (cols, rows);
                None
            }
            Err(problem) => Some(error(Some(id), &problem.to_string(), "ERESIZE")),
        }
    }

    /// The shell gets the signal (SIGHUP by default) and the PTY is released at once; its exit
    /// still reaches the subscribers.
    fn close(&self, id: &str, name: Option<&str>) -> Value {
        let mut state = self.lock();
        let Some(session) = state.sessions.get_mut(id) else {
            return error(Some(id), &format!("unknown session: {id}"), "ENOENT");
        };
        let sent = signal(name);
        // shortcut: only the shell is signalled, not its process tree; 28-3 adds the tree kill.
        if let Some(sig) = sent {
            signal_pid(session.pid, sig);
        }
        session.pty = None;
        session.exited = true;
        match (sent, name) {
            (None, Some(name)) => error(Some(id), &format!("Unknown signal: {name}"), "EKILL"),
            _ => json!({"type": "closed", "id": id}),
        }
    }

    fn list(&self) -> Value {
        let state = self.lock();
        let sessions: Vec<Value> = state
            .sessions
            .iter()
            .map(|(id, s)| json!({"id": id, "pid": s.pid, "cols": s.cols, "rows": s.rows, "alive": !s.exited}))
            .collect();
        json!({"type": "list-reply", "sessions": sessions})
    }

    /// Replay, when asked, is sent before any live output, under the same lock.
    fn subscribe(&self, conn: u64, id: &str, replay: bool, modes: bool) {
        let mut state = self.lock();
        let Some(session) = state.sessions.get(id) else {
            let text = format!("unknown session: {id}");
            state.send(conn, &error(Some(id), &text, "ENOENT"), &[]);
            return;
        };
        let buffered = if replay {
            session.ring.snapshot()
        } else {
            Vec::new()
        };
        let Some(c) = state.conns.get_mut(&conn) else {
            return;
        };
        c.subscriptions.insert(id.to_owned());
        if !buffered.is_empty() {
            state.send(conn, &json!({"type": "output", "id": id}), &buffered);
        }
        if modes {
            // shortcut: no mode tracking yet (28-3); hello-ack says so, so clients do not ask.
            state.send(
                conn,
                &json!({"type": "replay-complete", "id": id, "modes": null}),
                &[],
            );
        }
    }

    pub(super) fn output(&self, id: &str, serial: u64, chunk: Vec<u8>) {
        let mut state = self.lock();
        if !state.sessions.get(id).is_some_and(|s| s.serial == serial) {
            return;
        }
        state.broadcast(id, &json!({"type": "output", "id": id}), &chunk, false);
        if let Some(session) = state.sessions.get_mut(id) {
            session.ring.push(chunk, self.buffer_cap);
        }
    }

    /// The session leaves the store with its exit, as in Node: a later subscriber gets ENOENT.
    pub(super) fn exited(&self, id: &str, serial: u64, code: Value, signal: Value) {
        let mut state = self.lock();
        if !state.sessions.get(id).is_some_and(|s| s.serial == serial) {
            return;
        }
        let exit = json!({"type": "exit", "id": id, "code": code, "signal": signal});
        state.broadcast(id, &exit, &[], true);
        state.sessions.remove(id);
    }
}
