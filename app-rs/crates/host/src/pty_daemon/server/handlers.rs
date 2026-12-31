//! The requests (`handlers.ts` and `Server.dispatch`), with the Node daemon's replies, error
//! codes and messages.

use super::Daemon;
use super::colors::{Colors, Palette};
use super::kill::TreeKiller;
use super::session::{self, Session};
use super::spawn::{self, Meta};
use crate::pty_daemon::PROTOCOL;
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
        "colors" => {
            if let Some(palette) = Palette::parse(&message["colors"])
                && let Some(session) = daemon.lock().sessions.get_mut(id)
            {
                session
                    .colors
                    .configure(&palette, message["resetOverrides"] == true);
            }
            None
        }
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
    let mut ack = json!({
        "type": "hello-ack",
        "protocol": PROTOCOL,
        "daemonVersion": daemon.version,
        "daemonPid": std::process::id(),
    });
    // Left out until the probe answered: absent is unknown, while false makes a supervisor
    // replace this daemon.
    if let Some(healthy) = daemon.lock().trustd_healthy {
        ack["trustdHealthy"] = healthy.into();
    }
    ack["supportsModeSnapshots"] = true.into();
    ack["supportsColorQueries"] = true.into();
    ack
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
        let killer = TreeKiller::new(pid);
        let pty = match session::start(self, id, serial, spawned, &killer) {
            Ok(pty) => pty,
            Err(problem) => {
                killer.kill(Some(Signal::KILL));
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
                colors: Colors::new(meta.colors.as_ref(), meta.light()),
                modes: Default::default(),
                killer,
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

    /// The shell's tree gets the signal (SIGHUP by default, as a closing terminal sends), then
    /// SIGKILL rounds for what is left, and the PTY is released at once; the shell's exit still
    /// reaches the subscribers. An unknown signal name sends nothing but still escalates, as
    /// node-pty swallows it.
    fn close(&self, id: &str, name: Option<&str>) -> Value {
        let mut guard = self.lock();
        let state = &mut *guard;
        let Some(session) = state.sessions.get_mut(id) else {
            return error(Some(id), &format!("unknown session: {id}"), "ENOENT");
        };
        let chain = session.killer.kill(signal(name));
        session.pty = None;
        session.exited = true;
        state.keep_kill(chain);
        json!({"type": "closed", "id": id})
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
            let snapshot = state.sessions.get(id).map(|s| s.modes.snapshot());
            let done = json!({"type": "replay-complete", "id": id, "modes": snapshot});
            state.send(conn, &done, &[]);
        }
    }

    /// Colour queries are answered to the PTY and cut out; then the output goes out, and with
    /// it any disarm for modes a killed TUI leaked into the prompt.
    pub(super) fn output(self: &Arc<Self>, id: &str, serial: u64, chunk: Vec<u8>) {
        let mut state = self.lock();
        let Some(session) = state.sessions.get_mut(id).filter(|s| s.serial == serial) else {
            return;
        };
        let mut replies = Vec::new();
        let output = session
            .colors
            .feed(&chunk, &mut |reply| replies.push(reply));
        if let Some(pty) = &session.pty {
            for reply in replies {
                // From no connection: a failed write has nobody to tell.
                let _ = pty.input.send((0, reply));
            }
        }
        if !output.is_empty() {
            state.deliver(self, id, output);
        }
        let disarm = state
            .sessions
            .get_mut(id)
            .map(|s| s.modes.collect_disarm())
            .unwrap_or_default();
        if !disarm.is_empty() {
            state.deliver(self, id, disarm);
        }
    }

    /// The session leaves the store with its exit, as in Node: a later subscriber gets ENOENT.
    pub(super) fn exited(&self, id: &str, serial: u64, code: Value, signal: Value) {
        let mut state = self.lock();
        if !state.sessions.get(id).is_some_and(|s| s.serial == serial) {
            return;
        }
        let exit = json!({"type": "exit", "id": id, "code": code, "signal": signal});
        state.broadcast_exit(id, &exit);
        state.sessions.remove(id);
    }
}
