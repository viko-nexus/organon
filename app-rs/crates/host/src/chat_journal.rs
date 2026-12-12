//! Durable chat writes for Rust-owned sessions. Node still owns schema migrations.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{chat_db, db, js};

#[derive(Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub epoch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Starting,
    Running,
    AwaitingInput,
    Idle,
    NotLoaded,
    Offline,
    Dead,
}

#[derive(Debug, Clone)]
pub struct SessionState {
    pub status: SessionStatus,
    pub harness_session_id: Option<String>,
}

pub struct ChatJournal(Connection);

// Keep this namespace in step with chat-runtime/src/ownership.ts.
fn rust_owned(id: &str) -> bool {
    let Some(uuid) = id.strip_prefix("rust:") else {
        return false;
    };
    uuid.len() == 36
        && uuid.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
}

impl ChatJournal {
    pub fn open(host_db: &Path) -> Result<Self> {
        let path = chat_db::chat_db_path(host_db).context("missing chat database path")?;
        Ok(Self(db::open_read_write(&path)?))
    }

    pub fn session(&self, id: &str) -> Result<Option<Session>> {
        if !rust_owned(id) {
            return Ok(None);
        }
        Ok(chat_db::read_session_row(&self.0, id)?.map(|row| Session {
            id: row.session_id,
            epoch: row.epoch,
        }))
    }

    pub fn create(&mut self, scope: &str, harness: &str, now: i64) -> Result<Session> {
        ensure!(
            !scope.is_empty() && !harness.is_empty(),
            "missing chat scope or harness"
        );
        let session = Session {
            id: format!(
                "rust:{}",
                js::random_uuid().context("could not mint session ID")?
            ),
            epoch: js::random_uuid().context("could not mint journal epoch")?,
        };
        self.0.execute(
            "insert into chat_sessions_local
                (session_id, scope_id, harness, epoch, status, updated_at, closed_at)
             values (?1, ?2, ?3, ?4, 'starting', ?5, null)",
            params![session.id, scope, harness, session.epoch, now],
        )?;
        Ok(session)
    }

    pub fn append(
        &mut self,
        session: &Session,
        now: i64,
        states: &[SessionState],
    ) -> Result<Vec<Value>> {
        ensure!(rust_owned(&session.id), "session is not owned by Rust");
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = chat_db::read_session_row(&tx, &session.id)?.context("session not found")?;
        ensure!(row.epoch == session.epoch, "chat epoch changed");
        ensure!(!row.is_closed(), "chat is closed");
        let mut seq = chat_db::latest_seq(&tx, &session.id, &session.epoch)?;
        let mut status = row.status;
        let mut native_id = row.harness_session_id;
        let mut envelopes = Vec::with_capacity(states.len());
        for state in states {
            status = serde_json::to_value(&state.status)?
                .as_str()
                .context("missing session status")?
                .to_owned();
            if let Some(id) = &state.harness_session_id {
                ensure!(!id.is_empty(), "empty native session ID");
                native_id = Some(id.clone());
            }
            let mut event =
                json!({"type":"session","session":{"status":status,"harness":row.harness}});
            if let Some(id) = &native_id {
                event["session"]["harnessSessionId"] = json!(id);
            }
            seq = seq
                .checked_add(1)
                .filter(|seq| *seq <= 9_007_199_254_740_991)
                .context("chat sequence exhausted")?;
            tx.execute(
                "insert into chat_journal (session_id, epoch, seq, ts, event_json)
                 values (?1, ?2, ?3, ?4, ?5)",
                params![
                    session.id,
                    session.epoch,
                    i64::try_from(seq)?,
                    now,
                    serde_json::to_string(&event)?
                ],
            )?;
            envelopes.push(json!({"v":1,"sessionId":session.id,"cursor":{"epoch":session.epoch,"seq":seq},"ts":now,"event":event}));
        }
        if !states.is_empty() {
            tx.execute(
                "update chat_sessions_local set status=?1, harness_session_id=?2, updated_at=?3
                  where session_id=?4 and epoch=?5",
                params![status, native_id, now, session.id, session.epoch],
            )?;
        }
        tx.commit()?;
        Ok(envelopes)
    }

    pub fn close(&mut self, session: &Session, now: i64, by_user: bool) -> Result<()> {
        ensure!(rust_owned(&session.id), "session is not owned by Rust");
        ensure!(now > 0, "invalid chat close time");
        let rows = self.0.execute(
            "update chat_sessions_local
                set closed_at = case when coalesce(closed_at, 0) = 0 then ?1 else closed_at end,
                    closed_by_user = closed_by_user or ?2
              where session_id = ?3 and epoch = ?4",
            params![now, by_user, session.id, session.epoch],
        )?;
        ensure!(rows == 1, "chat session or epoch not found");
        Ok(())
    }
}
