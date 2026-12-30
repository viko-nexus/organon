//! Durable chat writes for Rust-owned sessions. Node still owns schema migrations.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Map, Value, json};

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

pub enum TextTurnOutcome {
    Completed,
    Interrupted,
    Failed(crate::turn_failure::TurnError),
}

pub struct ChatJournal(Connection);

pub(crate) enum CreateReceipt {
    Claimed,
    Node,
    Rust(Session),
}

// Keep this namespace in step with app/packages/chat/src/core/rustSession/rustSession.ts.
pub(crate) fn rust_owned(id: &str) -> bool {
    id.strip_prefix("rust:").is_some_and(uuid_shape)
}

/// Whether this host ever ran a chat. A chat database that is missing or unreadable has none.
pub(crate) fn has_rust_chats(host_db: &Path) -> bool {
    let Some(path) = chat_db::chat_db_path(host_db).filter(|path| path.is_file()) else {
        return false;
    };
    db::open_read_only(&path)
        .and_then(|conn| {
            Ok(conn.query_row(
                "select exists(select 1 from chat_sessions_local where session_id like 'rust:%')",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap_or_else(|error| {
            eprintln!("[chat-journal] could not look for Rust chats: {error:#}");
            false
        })
}

pub(crate) fn uuid_shape(uuid: &str) -> bool {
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

    pub(crate) fn row(&self, session: &Session) -> Result<chat_db::ChatSessionRow> {
        let row = chat_db::read_session_row(&self.0, &session.id)?.context("session not found")?;
        ensure!(row.epoch == session.epoch, "chat epoch changed");
        Ok(row)
    }

    /// The workspace a Rust chat belongs to.
    pub(crate) fn scope(&self, id: &str) -> Result<Option<String>> {
        if !rust_owned(id) {
            return Ok(None);
        }
        Ok(chat_db::read_session_row(&self.0, id)?.map(|row| row.scope_id))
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

    /// Receipts older than this go, except a Rust receipt whose chat still exists: a client
    /// retries a create within seconds, and a Rust chat answers its retry for as long as it lives.
    pub(crate) const RECEIPT_RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;

    fn ensure_create_receipts(&self, now: i64) -> Result<()> {
        // Only the isolated native router uses this table, never production (main.rs serves
        // `front_door::router`), so no earlier table needs `created_at`. Node's schema is unchanged.
        self.0.execute_batch(
            "create table if not exists rust_chat_create_receipts (
                command_id text primary key,
                owner text not null check (owner in ('pending', 'node', 'rust')),
                session_id text,
                epoch text,
                created_at integer not null default 0
             )",
        )?;
        self.0.execute(
            "delete from rust_chat_create_receipts
             where created_at < ?1
               and (owner != 'rust' or not exists
                    (select 1 from chat_sessions_local s where s.session_id = rust_chat_create_receipts.session_id))",
            [now - Self::RECEIPT_RETENTION_MS],
        )?;
        Ok(())
    }

    /// A launch takes at most five 15-second ACP steps, so a receipt pending this long belongs to
    /// a launch that failed past recovery or died with its host. `create_ready` writes the chat row,
    /// its journal and `owner = 'rust'` in one transaction, so a pending receipt never has a chat,
    /// and its child, if one outlived its host, exits on stdin EOF. The create may start again.
    pub(crate) const STALE_PENDING_MS: i64 = 10 * 60 * 1000;

    fn stale_pending(tx: &rusqlite::Transaction<'_>, command_id: &str, now: i64) -> Result<bool> {
        Ok(tx
            .query_row(
                "select 1 from rust_chat_create_receipts
                 where command_id = ?1 and owner = 'pending' and created_at < ?2",
                params![command_id, now - Self::STALE_PENDING_MS],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub(crate) fn reserve_node_creates(&mut self, command_ids: &[String], now: i64) -> Result<()> {
        self.ensure_create_receipts(now)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for id in command_ids {
            if Self::stale_pending(&tx, id, now)? {
                tx.execute(
                    "update rust_chat_create_receipts set owner = 'node', created_at = ?2 where command_id = ?1",
                    params![id, now],
                )?;
                continue;
            }
            let owner: Option<String> = tx
                .query_row(
                    "select owner from rust_chat_create_receipts where command_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;
            match owner.as_deref() {
                None => {
                    tx.execute(
                        "insert into rust_chat_create_receipts (command_id, owner, created_at) values (?1, 'node', ?2)",
                        params![id, now],
                    )?;
                }
                Some("node") => {}
                _ => anyhow::bail!("Create is already owned by Rust or pending"),
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn claim_create(&mut self, command_id: &str, now: i64) -> Result<CreateReceipt> {
        self.ensure_create_receipts(now)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if Self::stale_pending(&tx, command_id, now)? {
            tx.execute(
                "update rust_chat_create_receipts set created_at = ?2 where command_id = ?1",
                params![command_id, now],
            )?;
            tx.commit()?;
            return Ok(CreateReceipt::Claimed);
        }
        let receipt = tx
            .query_row(
                "select owner, session_id, epoch from rust_chat_create_receipts where command_id = ?1",
                [command_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?)),
            )
            .optional()?;
        let receipt = match receipt {
            Some((owner, _, _)) if owner == "node" => CreateReceipt::Node,
            Some((owner, Some(id), Some(epoch))) if owner == "rust" => {
                CreateReceipt::Rust(Session { id, epoch })
            }
            Some(_) => anyhow::bail!("Native create is pending or its outcome is unknown"),
            None => {
                tx.execute(
                    "insert into rust_chat_create_receipts (command_id, owner, created_at) values (?1, 'pending', ?2)",
                    params![command_id, now],
                )?;
                CreateReceipt::Claimed
            }
        };
        tx.commit()?;
        Ok(receipt)
    }

    pub(crate) fn send_create_to_node(&self, command_id: &str) -> Result<()> {
        ensure!(
            self.0.execute(
                "update rust_chat_create_receipts set owner = 'node' where command_id = ?1 and owner = 'pending'",
                [command_id],
            )? == 1,
            "Native create no longer has a pending receipt"
        );
        Ok(())
    }

    /// Node's chat for a create it ran, kept the first time so a retry after a Node restart gets
    /// the same chat. Only a Node receipt takes it.
    pub(crate) fn keep_node_create(&self, command_id: &str, session: &Session) -> Result<()> {
        self.0.execute(
            "update rust_chat_create_receipts set session_id = ?2, epoch = ?3
             where command_id = ?1 and owner = 'node' and session_id is null",
            params![command_id, session.id, session.epoch],
        )?;
        Ok(())
    }

    pub(crate) fn node_create_answers(
        &self,
        command_ids: &[String],
    ) -> Result<Vec<Option<Session>>> {
        command_ids
            .iter()
            .map(|id| {
                Ok(self
                    .0
                    .query_row(
                        "select session_id, epoch from rust_chat_create_receipts
                         where command_id = ?1 and owner = 'node' and session_id is not null and epoch is not null",
                        [id],
                        |row| Ok(Session { id: row.get(0)?, epoch: row.get(1)? }),
                    )
                    .optional()?)
            })
            .collect()
    }

    /// `SelectionMemory.get`: the picks a new chat under `scope` starts from.
    pub(crate) fn remembered(&self, scope: &str) -> Result<Vec<(String, String)>> {
        let mut rows = self
            .0
            .prepare("select category, value from chat_selections where harness = ?1")?;
        let picks = rows
            .query_map([scope], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(picks)
    }

    /// The chat's current session state, as its last session event holds it.
    pub(crate) fn session_state(&self, session: &Session) -> Result<Value> {
        // A plain read: Node writes this database too, so no write lock is taken for it.
        let row = self.row(session)?;
        Ok(Value::Object(last_session_state(&self.0, &row)?))
    }

    /// Records what the agent reported about its mode, model or options, and remembers a pick
    /// the user made, as Node's `rememberTaken`.
    pub(crate) fn update_session(
        &mut self,
        session: &Session,
        now: i64,
        patch: &Value,
        remember: Option<(&str, &str, &str)>,
    ) -> Result<Vec<Value>> {
        let (tx, row) = self.open_session(session)?;
        if let Some((scope, category, value)) = remember {
            tx.execute(
                "insert into chat_selections (harness, category, value, updated_at) values (?1, ?2, ?3, ?4)
                 on conflict (harness, category) do update set value = excluded.value, updated_at = excluded.updated_at",
                params![scope, category, value, now],
            )?;
        }
        let mut state = session_event(&row);
        merge_into(&mut state["session"], patch);
        append_events(tx, &row, now, vec![state])
    }

    pub(crate) fn create_ready(
        &mut self,
        command_id: &str,
        now: i64,
        native_id: String,
        start: crate::native_chat::Start,
        launched: &crate::native_chat::Launched,
        history: Vec<Value>,
    ) -> Result<Session> {
        let (scope, harness) = (start.workspace.as_str(), launched.harness.as_str());
        ensure!(
            !scope.is_empty() && !native_id.is_empty(),
            "missing session fields"
        );
        let session = Session {
            id: format!(
                "rust:{}",
                js::random_uuid().context("could not mint session ID")?
            ),
            epoch: js::random_uuid().context("could not mint journal epoch")?,
        };
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "update rust_chat_create_receipts set owner = 'rust', session_id = ?2, epoch = ?3 where command_id = ?1 and owner = 'pending'",
                params![command_id, session.id, session.epoch],
            )? == 1,
            "Native create no longer has a pending receipt"
        );
        tx.execute(
            "insert into chat_sessions_local (session_id,scope_id,harness,epoch,status,updated_at,closed_at,harness_session_id,agent_config_id,agent_profile_id) values (?1,?2,?3,?4,'idle',?5,null,?6,?7,?8)",
            params![session.id, scope, harness, session.epoch, now, native_id, start.agent_config_id, start.agent_profile_id],
        )?;
        let row =
            chat_db::read_session_row(&tx, &session.id)?.context("missing new chat session")?;
        let taken = |pick: &str| pick == "mode" || launched.taken.contains(&pick);
        let picks = start.remembered_picks().into_iter();
        for (category, value) in picks.filter(|(pick, _)| taken(pick)) {
            tx.execute(
                "insert into chat_selections (harness, category, value, updated_at) values (?1, ?2, ?3, ?4)
                 on conflict (harness, category) do update set value = excluded.value, updated_at = excluded.updated_at",
                params![launched.selection_scope, category, value, now],
            )?;
        }
        let mut state = session_event(&row);
        merge_into(&mut state["session"], &launched.session);
        let mut events = history;
        events.push(state);
        append_events(tx, &row, now, events)?;
        Ok(session)
    }

    /// `transcriptBefore`: each turn and item shown before `item`, in its last version, for a new
    /// chat to start with. All of them without an `item`.
    pub(crate) fn transcript(
        &self,
        session: &Session,
        item: Option<&str>,
        now: i64,
    ) -> Result<Transcript> {
        let mut rows = self.0.prepare(
            "select event_json from chat_journal where session_id = ?1 and epoch = ?2 order by seq",
        )?;
        let envelopes = rows
            .query_map([&session.id, &session.epoch], |row| row.get::<_, String>(0))?
            .enumerate()
            .map(|(seq, text)| {
                let event: Value = serde_json::from_str(&text?)?;
                Ok(json!({"cursor":{"epoch":session.epoch,"seq":seq},"event":event}))
            })
            .collect::<Result<Vec<_>>>()?;
        let snapshot = chat_db::reduce_envelopes(&envelopes);
        let mut turns: Vec<(String, Vec<Value>)> = Vec::new();
        for (_, stored) in &snapshot.items {
            let (item, turn) = (
                &stored["item"],
                stored["turnId"].as_str().unwrap_or_default(),
            );
            if item["queued"] == true || item["discarded"] == true {
                continue;
            }
            match turns.iter_mut().find(|(id, _)| id == turn) {
                Some((_, items)) => items.push(item.clone()),
                None => turns.push((turn.to_owned(), vec![item.clone()])),
            }
        }
        let start = |value: &Value| value["startedAtMs"].as_i64().unwrap_or_default();
        for (_, items) in &mut turns {
            items.sort_by(|a, b| (start(a), a["id"].as_str()).cmp(&(start(b), b["id"].as_str())));
        }
        let mut turns: Vec<_> = turns
            .into_iter()
            .map(|(id, items)| {
                let turn = snapshot.turns.iter().find(|(other, _)| *other == id);
                let turn = turn.map(|(_, turn)| turn.clone());
                (start(turn.as_ref().unwrap_or(&items[0])), id, turn, items)
            })
            .collect();
        turns.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));

        let mut transcript = Transcript::default();
        for (_, id, turn, items) in turns {
            let at = item.and_then(|item| items.iter().position(|other| other["id"] == item));
            let before = at.unwrap_or(items.len());
            let kept = items
                .into_iter()
                .take(before)
                .filter(|item| item["kind"] != "approval_request" || item["status"] != "pending");
            let mut kept: Vec<Value> = kept.collect();
            // Only the chat it came from still runs the turn or its background work, so nothing here
            // may look unfinished.
            kept.retain(|item| item["text"] != "" || !item["completedAtMs"].is_null());
            for item in &mut kept {
                cancel_running_tool(item, now);
            }
            let running = turn
                .as_ref()
                .is_some_and(|turn| turn["status"] == "running");
            if !kept.is_empty()
                && let Some(mut turn) = turn
            {
                if running {
                    turn["status"] = json!("interrupted");
                    turn["completedAtMs"] = json!(now);
                }
                transcript.events.push(json!({"type":"turn","turn":turn}));
            }
            for item in kept {
                if item["kind"] == "agent_message"
                    && item.get("parentItemId").is_none()
                    && let Some(message) = item["agentMessageId"].as_str()
                {
                    transcript.last_message = Some(message.to_owned());
                }
                transcript
                    .events
                    .push(json!({"type":"item","item":item,"turnId":id}));
            }
            if let Some(at) = at {
                transcript.mid_turn = at > 0;
                return Ok(transcript);
            }
        }
        ensure!(item.is_none(), "That message is not in this chat");
        Ok(transcript)
    }

    /// The Rust chats in `scope` bound to this agent session, open ones and the latest first.
    pub(crate) fn on_agent_session(
        &self,
        scope: &str,
        harness: &str,
        native_id: &str,
    ) -> Result<Vec<chat_db::ChatSessionRow>> {
        let mut rows = self.any_on_agent_session(scope, harness, native_id)?;
        rows.retain(|row| rust_owned(&row.session_id));
        Ok(rows)
    }

    /// The same for the chats of both hosts: the open ones first, then the newest.
    pub(crate) fn any_on_agent_session(
        &self,
        scope: &str,
        harness: &str,
        native_id: &str,
    ) -> Result<Vec<chat_db::ChatSessionRow>> {
        let ids: Vec<String> = self
            .0
            .prepare(
                "select session_id from chat_sessions_local
                  where scope_id = ?1 and harness = ?2 and harness_session_id = ?3
                  order by coalesce(closed_at, 0) = 0 desc, updated_at desc, rowid desc",
            )?
            .query_map([scope, harness, native_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.iter()
            .filter_map(|id| chat_db::read_session_row(&self.0, id).transpose())
            .map(|row| Ok(row?))
            .collect()
    }

    /// The chat that goes on with `row`'s conversation: `row`, or the one a resume made of it.
    pub(crate) fn newest(&self, row: chat_db::ChatSessionRow) -> Result<chat_db::ChatSessionRow> {
        let Some(native_id) = row
            .harness_session_id
            .as_deref()
            .filter(|_| row.is_closed())
        else {
            return Ok(row);
        };
        let chats = self.on_agent_session(&row.scope_id, &row.harness, native_id)?;
        let newest = chats
            .into_iter()
            .find(|chat| chat.agent_profile_id == row.agent_profile_id);
        Ok(newest.unwrap_or(row))
    }

    /// Whether the host cut off the chat's last turn after `since`. Not when a person paused its
    /// queue: going on would run what they held back.
    pub(crate) fn was_cut_off(&self, row: &chat_db::ChatSessionRow, since: i64) -> Result<bool> {
        let Some(turn) = last_turn(&self.0, row)? else {
            return Ok(false);
        };
        let cut = turn["status"] == "interrupted"
            && turn["error"]["kind"] == "host_stopped"
            && turn["completedAtMs"].as_i64().is_some_and(|at| at > since);
        Ok(cut && !paused_by_person(&last_session_state(&self.0, row)?))
    }

    /// The chats to offer at launch: open ones the host cut off after `since`, also while their
    /// pane opens them again.
    pub(crate) fn cut_off(&self, since: i64, now: i64) -> Result<Vec<crate::native_chat::CutOff>> {
        let ids: Vec<String> = self
            .0
            .prepare(
                "select session_id from chat_sessions_local
                  where updated_at > ?1 and status = 'idle' order by updated_at desc",
            )?
            .query_map([since], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut chats = Vec::new();
        for id in ids.into_iter().filter(|id| rust_owned(id)) {
            let Some(row) = chat_db::read_session_row(&self.0, &id)? else {
                continue;
            };
            if row.is_closed() && !crate::native_chat::reopening(&row, now) {
                continue;
            }
            let row = self.newest(row)?;
            if row.session_id != id || !self.was_cut_off(&row, since)? {
                continue;
            }
            chats.push(crate::native_chat::CutOff {
                session: row.session_id,
                workspace: row.scope_id,
                harness: row.harness,
                title: row.title,
            });
        }
        Ok(chats)
    }

    /// Settles a create with a chat that already runs, as Node's `alreadyRunning`.
    pub(crate) fn answer_create(&self, command_id: &str, session: &Session) -> Result<()> {
        ensure!(
            self.0.execute(
                "update rust_chat_create_receipts set owner = 'rust', session_id = ?2, epoch = ?3 where command_id = ?1 and owner = 'pending'",
                params![command_id, session.id, session.epoch],
            )? == 1,
            "Native create no longer has a pending receipt"
        );
        Ok(())
    }

    /// Forgets a create that made no chat and that Node may not run either.
    pub(crate) fn drop_create(&self, command_id: &str) -> Result<()> {
        self.0.execute(
            "delete from rust_chat_create_receipts where command_id = ?1 and owner = 'pending'",
            [command_id],
        )?;
        Ok(())
    }

    /// Forgets a create whose new chat could not be used, so the same command makes another.
    pub(crate) fn undo_create(&self, command_id: &str) -> Result<()> {
        self.0.execute(
            "delete from rust_chat_create_receipts where command_id = ?1",
            [command_id],
        )?;
        Ok(())
    }

    /// The chat that carries on `source` once its agent session is open again. Node gives it a
    /// new ID and replays the agent's history into it; here the journal itself is copied, which
    /// also keeps approvals, plans and notices. `source` is closed in the same transaction; when
    /// it was Node's, so is every other Node chat on that agent session, so Node starts none.
    /// `config` is the agent configuration it runs under now, which the next reopen keeps.
    /// Prompts it still had queued wait, paused, until the person resumes them.
    pub(crate) fn resume_ready(
        &mut self,
        source: &Session,
        command_id: &str,
        now: i64,
        native_id: &str,
        config: Option<&str>,
        launched: &crate::native_chat::Launched,
    ) -> Result<(Session, std::collections::VecDeque<QueuedPrompt>)> {
        ensure!(
            !source.id.is_empty() && !native_id.is_empty(),
            "missing session fields"
        );
        let session = Session {
            id: format!(
                "rust:{}",
                js::random_uuid().context("could not mint session ID")?
            ),
            epoch: js::random_uuid().context("could not mint journal epoch")?,
        };
        // Node can leave the row of a chat it stopped as running, and says itself what it runs.
        let from_node = !rust_owned(&source.id);
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "update rust_chat_create_receipts set owner = 'rust', session_id = ?2, epoch = ?3 where command_id = ?1 and owner = 'pending'",
                params![command_id, session.id, session.epoch],
            )? == 1,
            "Native create no longer has a pending receipt"
        );
        ensure!(
            tx.execute(
                "insert into chat_sessions_local
                    (session_id, scope_id, harness, epoch, status, updated_at, closed_at,
                     harness_session_id, agent_config_id, agent_profile_id, title)
                 select ?1, scope_id, harness, ?2, 'idle', ?3, null, ?4, ?8, agent_profile_id, title
                   from chat_sessions_local
                  where session_id = ?5 and epoch = ?6
                    and (?7 or status not in ('starting', 'running', 'awaiting_input'))",
                params![
                    session.id,
                    session.epoch,
                    now,
                    native_id,
                    source.id,
                    source.epoch,
                    from_node,
                    config
                ],
            )? == 1,
            "The chat to resume is still running or no longer exists"
        );
        // shortcut: every resume copies the whole journal; copy only each item's last version if
        // chat.db grows from it. Retention deletes the old copies.
        tx.execute(
            "insert into chat_journal (session_id, epoch, seq, ts, event_json)
             select ?1, ?2, seq, ts, event_json from chat_journal where session_id = ?3 and epoch = ?4",
            params![session.id, session.epoch, source.id, source.epoch],
        )?;
        tx.execute(
            "update chat_sessions_local
                set closed_at = case when coalesce(closed_at, 0) = 0 then ?1 else closed_at end
              where session_id = ?2
                 or (?3 and session_id not like 'rust:%'
                     and (scope_id, harness, harness_session_id) in
                         (select scope_id, harness, harness_session_id
                            from chat_sessions_local where session_id = ?2))",
            params![now, source.id, from_node],
        )?;
        let queued = queued_prompts(&tx, &session)?;
        let row =
            chat_db::read_session_row(&tx, &session.id)?.context("missing resumed chat session")?;
        let mut events = Vec::with_capacity(2);
        let last_turn: Option<String> = tx
            .query_row(
                "select json_extract(event_json, '$.turn.id') from chat_journal
                  where session_id = ?1 and epoch = ?2 and json_extract(event_json, '$.type') = 'turn'
                  order by seq desc limit 1",
                params![session.id, session.epoch],
                |event| event.get(0),
            )
            .optional()?
            .flatten();
        // A chat that never ran a turn lost nothing, so only one with history says so.
        if launched.lost
            && let Some(turn) = last_turn
        {
            events.push(json!({"type":"item","turnId":turn,"item":{
                "id":format!("notice:{}", js::random_uuid().context("could not mint notice ID")?),
                "kind":"notice","noticeKind":"info","startedAtMs":now,"completedAtMs":now,
                "text":"The agent no longer has this conversation, so it starts again without it."
            }}));
        }
        let held = paused_by_person(&last_session_state(&tx, &row)?);
        let mut state = session_event(&row);
        merge_into(&mut state["session"], &launched.session);
        merge_into(
            &mut state["session"],
            &if queued.is_empty() {
                json!({"queuePaused":false,"usageLimit":null})
            } else {
                json!({"queuePaused":true,"queuePausedByLimit":false,"queuePausedByShutdown":!held,"usageLimit":null})
            },
        );
        // A chat opened again on purpose is not the one that went on elsewhere.
        state["session"]["movedTo"] = Value::Null;
        events.push(state);
        append_events(tx, &row, now, events)?;
        Ok((session, queued))
    }

    /// Node's `purgeInactiveSessions` for Rust chats: those with no activity since `before`, but
    /// none in `keep`, go with their whole history. The deleted text is overwritten on disk
    /// instead of rewriting the file as Node does, since Node uses this database meanwhile.
    /// `node_rows` (7-r4, D-128): Node runs no chats, so its closed ones go by the same rule; an
    /// open one waits for its pane to open it here.
    pub fn purge_inactive(
        &mut self,
        before: i64,
        keep: &[String],
        node_rows: bool,
    ) -> Result<usize> {
        self.0.pragma_update(None, "secure_delete", "on")?;
        let expired: Vec<(String, bool)> = self
            .0
            .prepare(
                "select session_id, coalesce(closed_at, 0) != 0 from chat_sessions_local
                  where updated_at < ?1",
            )?
            .query_map([before], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut purged = 0;
        for (id, _) in expired
            .iter()
            .filter(|(id, closed)| (rust_owned(id) || (node_rows && *closed)) && !keep.contains(id))
        {
            // One chat at a time: Node waits 5 seconds at most to write to this database.
            let tx = self
                .0
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            for table in ["chat_journal", "chat_sync_state", "chat_sessions_local"] {
                tx.execute(&format!("delete from {table} where session_id = ?1"), [id])?;
            }
            tx.commit()?;
            purged += 1;
        }
        if purged > 0 {
            // The write-ahead log still holds the old pages; a busy database keeps them until
            // its next checkpoint.
            self.0
                .query_row("pragma wal_checkpoint(truncate)", [], |_| Ok(()))?;
        }
        Ok(purged)
    }

    pub fn append(
        &mut self,
        session: &Session,
        now: i64,
        states: &[SessionState],
    ) -> Result<Vec<Value>> {
        let (tx, mut row) = self.open_session(session)?;
        if matches!(row.status.as_str(), "running" | "awaiting_input") {
            let active = tx
                .query_row(
                    "select json_extract(event_json, '$.turn.status') = 'running'
                   from chat_journal where session_id=?1 and epoch=?2
                    and json_extract(event_json, '$.type') = 'turn' order by seq desc limit 1",
                    params![row.session_id, row.epoch],
                    |event| event.get::<_, bool>(0),
                )
                .optional()?
                .unwrap_or(false);
            ensure!(
                !active,
                "settle the active turn before changing chat status"
            );
        }
        let mut events = Vec::with_capacity(states.len());
        for state in states {
            row.status = serde_json::to_value(&state.status)?
                .as_str()
                .context("missing session status")?
                .to_owned();
            if let Some(id) = &state.harness_session_id {
                ensure!(!id.is_empty(), "empty native session ID");
                row.harness_session_id = Some(id.clone());
            }
            events.push(session_event(&row));
        }
        append_events(tx, &row, now, events)
    }

    pub fn begin_text_turn(
        &mut self,
        session: &Session,
        now: i64,
        client_id: &str,
        text: &str,
    ) -> Result<(String, Vec<Value>)> {
        self.begin_prompt_turn(
            session,
            now,
            client_id,
            &[json!({"type":"text","text":text})],
        )
    }

    pub(crate) fn begin_prompt_turn(
        &mut self,
        session: &Session,
        now: i64,
        client_id: &str,
        content: &[Value],
    ) -> Result<(String, Vec<Value>)> {
        let turn = js::random_uuid().context("could not mint turn ID")?;
        let item = js::random_uuid().context("could not mint item ID")?;
        self.begin_turn(session, now, client_id, content, &item, turn)
    }

    /// Starts the turn a queued prompt was given when it was queued, as Node's `delivered`.
    pub(crate) fn begin_queued_turn(
        &mut self,
        session: &Session,
        now: i64,
        prompt: &QueuedPrompt,
    ) -> Result<(String, Vec<Value>)> {
        self.begin_turn(
            session,
            now,
            &prompt.client,
            &prompt.content,
            &prompt.item,
            prompt.turn.clone(),
        )
    }

    fn begin_turn(
        &mut self,
        session: &Session,
        now: i64,
        client_id: &str,
        content: &[Value],
        item: &str,
        turn: String,
    ) -> Result<(String, Vec<Value>)> {
        ensure!(!client_id.is_empty(), "missing prompt client ID");
        let (tx, mut row) = self.open_session(session)?;
        begin(&mut row)?;
        let events = vec![
            json!({"type":"item", "turnId":turn, "item":{
                "id":item,"kind":"user_message","clientId":client_id,"startedAtMs":now,
                "content":shown(content)
            }}),
            json!({"type":"turn","turn":{"id":turn,"status":"running","startedAtMs":now}}),
            session_event(&row),
        ];
        Ok((turn, append_events(tx, &row, now, events)?))
    }

    /// A prompt sent while the chat is busy, written as Node writes it: a `queued` user message
    /// under the turn it will start. Written again with new content, or `discarded` once removed.
    pub(crate) fn write_queued(
        &mut self,
        session: &Session,
        now: i64,
        prompt: &QueuedPrompt,
        queued: bool,
    ) -> Result<Vec<Value>> {
        let (tx, row) = self.open_session(session)?;
        let mut item = json!({
            "id":prompt.item,"kind":"user_message","clientId":prompt.client,
            "startedAtMs":prompt.queued_at,"content":shown(&prompt.content)
        });
        item[if queued { "queued" } else { "discarded" }] = json!(true);
        append_events(
            tx,
            &row,
            now,
            vec![json!({"type":"item","turnId":prompt.turn,"item":item})],
        )
    }

    /// A prompt handed to the running turn, written under it as Node's `injectInto` does.
    pub(crate) fn write_steered(
        &mut self,
        session: &Session,
        turn: &str,
        now: i64,
        prompt: &QueuedPrompt,
    ) -> Result<Vec<Value>> {
        let item = json!({
            "id":prompt.item,"kind":"user_message","clientId":prompt.client,
            "startedAtMs":now,"content":shown(&prompt.content)
        });
        self.record_item(session, turn, item, now)
    }

    /// An item of the active turn, such as a tool call or a finished reply segment.
    pub(crate) fn record_item(
        &mut self,
        session: &Session,
        turn: &str,
        item: Value,
        now: i64,
    ) -> Result<Vec<Value>> {
        let (tx, row) = self.open_session(session)?;
        let active: Option<String> = tx.query_row(
            "select json_extract(event_json,'$.turn.id') from chat_journal where session_id=?1 and epoch=?2
             and json_extract(event_json,'$.type')='turn' order by seq desc limit 1",
            params![row.session_id,row.epoch], |event|event.get(0),
        ).optional()?;
        ensure!(
            active.as_deref() == Some(turn)
                && matches!(row.status.as_str(), "running" | "awaiting_input"),
            "turn is not active"
        );
        append_events(
            tx,
            &row,
            now,
            vec![json!({"type":"item","turnId":turn,"item":item})],
        )
    }

    /// Says what a review did, under the turn that started it, which may have ended since. `said`
    /// is what the notice holds, or a whole earlier one to write again.
    pub(crate) fn note_review(
        &mut self,
        session: &Session,
        turn: &str,
        now: i64,
        said: &Value,
    ) -> Result<Vec<Value>> {
        let id = js::random_uuid().context("could not mint item ID")?;
        let mut item = json!({
            "id":id,"kind":"notice","noticeKind":"info","startedAtMs":now,"completedAtMs":now
        });
        merge_into(&mut item, said);
        self.record_late(session, turn, item, now)
    }

    /// An item of work that can outlive its turn.
    pub(crate) fn record_late(
        &mut self,
        session: &Session,
        turn: &str,
        item: Value,
        now: i64,
    ) -> Result<Vec<Value>> {
        let (tx, row) = self.open_session(session)?;
        append_events(
            tx,
            &row,
            now,
            vec![json!({"type":"item","turnId":turn,"item":item})],
        )
    }

    /// A turn the agent starts by itself: `reopen`, the chat's last turn, or one of its own.
    /// Returns its ID and start.
    pub(crate) fn begin_own_turn(
        &mut self,
        session: &Session,
        now: i64,
        reopen: Option<&str>,
    ) -> Result<(String, i64, Vec<Value>)> {
        let (tx, mut row) = self.open_session(session)?;
        begin(&mut row)?;
        let mut turn = match reopen {
            Some(id) => last_turn(&tx, &row)?
                .filter(|turn| turn["id"] == id)
                .context("turn is not the last one")?,
            None => {
                let id = js::random_uuid().context("could not mint turn ID")?;
                json!({"id":id,"startedAtMs":now})
            }
        };
        turn["status"] = json!("running");
        if let Some(fields) = turn.as_object_mut() {
            fields.remove("completedAtMs");
        }
        let id = turn["id"].as_str().context("invalid turn ID")?.to_owned();
        let started = turn["startedAtMs"].as_i64().unwrap_or(now);
        let events = vec![json!({"type":"turn","turn":turn}), session_event(&row)];
        Ok((id, started, append_events(tx, &row, now, events)?))
    }

    /// Writes the running turn again with the agent's latest report on the whole session.
    pub(crate) fn note_session_usage(
        &mut self,
        session: &Session,
        turn: &str,
        now: i64,
        usage: &Value,
    ) -> Result<Vec<Value>> {
        let (tx, row) = self.open_session(session)?;
        let mut last = last_turn(&tx, &row)?.context("missing active turn")?;
        ensure!(
            last["id"] == turn && last["status"] == "running",
            "turn is not active"
        );
        last["sessionUsage"] = usage.clone();
        append_events(tx, &row, now, vec![json!({"type":"turn","turn":last})])
    }

    pub(crate) fn record_approval(
        &mut self,
        session: &Session,
        turn: &str,
        item: Value,
        now: i64,
        waiting: bool,
    ) -> Result<Vec<Value>> {
        let (tx, mut row) = self.open_session(session)?;
        ensure!(
            matches!(row.status.as_str(), "running" | "awaiting_input" | "idle"),
            "chat does not run"
        );
        let running = last_turn(&tx, &row)?.is_some_and(|turn| turn["status"] == "running");
        row.status = match (waiting, running) {
            (true, _) => "awaiting_input",
            (false, true) => "running",
            (false, false) => "idle",
        }
        .into();
        let state = session_event(&row);
        append_events(
            tx,
            &row,
            now,
            vec![json!({"type":"item","turnId":turn,"item":item}), state],
        )
    }

    pub fn finish_text_turn(
        &mut self,
        session: &Session,
        turn: &str,
        now: i64,
        item_id: &str,
        reply: &str,
        outcome: TextTurnOutcome,
    ) -> Result<Vec<Value>> {
        let ending = TurnEnding {
            item: item_id.to_owned(),
            text: reply.to_owned(),
            ..TurnEnding::default()
        };
        self.finish_turn(session, turn, now, outcome, ending)
    }

    pub(crate) fn finish_turn(
        &mut self,
        session: &Session,
        turn: &str,
        now: i64,
        outcome: TextTurnOutcome,
        ending: TurnEnding,
    ) -> Result<Vec<Value>> {
        let (item_id, reply) = (ending.item.as_str(), ending.text.as_str());
        let (tx, mut row) = self.open_session(session)?;
        ensure!(
            matches!(row.status.as_str(), "running" | "awaiting_input"),
            "chat is not running"
        );
        let mut last = last_turn(&tx, &row)?.context("missing active turn")?;
        ensure!(
            last["id"] == turn && last["status"] == "running",
            "turn is not active"
        );
        let started_at = last["startedAtMs"].as_i64().unwrap_or(now);
        let (status, error) = match outcome {
            TextTurnOutcome::Completed => ("completed", None),
            TextTurnOutcome::Interrupted => ("interrupted", None),
            TextTurnOutcome::Failed(error) => ("failed", Some(error)),
        };
        let mut events = Vec::with_capacity(3);
        let now = now.max(started_at);
        let has_item: bool = tx.query_row(
            "select exists(select 1 from chat_journal where session_id=?1 and epoch=?2
             and json_extract(event_json,'$.item.id')=?3)",
            params![row.session_id, row.epoch, item_id],
            |event| event.get(0),
        )?;
        if !reply.is_empty() || has_item {
            let mut item = json!({
                "id":item_id,"kind":"agent_message","text":reply,
                "startedAtMs":ending.started.unwrap_or(started_at),"completedAtMs":now
            });
            if let Some(message) = &ending.message {
                item["agentMessageId"] = json!(message);
            }
            events.push(json!({"type":"item","turnId":turn,"item":item}));
        }
        last["status"] = json!(status);
        last["completedAtMs"] = json!(now);
        let mut settled = json!({"type":"turn","turn":last});
        merge_into(&mut settled["turn"], &Value::Object(ending.usage));
        let notice = match &error {
            Some(error) => Some(("error", error.message.clone())),
            None => ending.notice.map(|text| ("info", text)),
        };
        if let Some(error) = error {
            settled["turn"]["error"] = json!(error);
        }
        row.status = if status == "failed" && !ending.alive {
            "dead"
        } else if ending.waiting {
            "awaiting_input"
        } else {
            "idle"
        }
        .into();
        events.push(settled);
        if let Some((kind, text)) = notice.filter(|(_, text)| !text.is_empty()) {
            let id = js::random_uuid().context("could not mint notice ID")?;
            events.push(json!({"type":"item","turnId":turn,"item":{
                "id":format!("notice:{id}"),"kind":"notice","noticeKind":kind,"text":text,
                "startedAtMs":now,"completedAtMs":now
            }}));
        }
        let mut state = session_event(&row);
        merge_into(&mut state["session"], &Value::Object(ending.session));
        events.push(state);
        append_events(tx, &row, now, events)
    }

    fn open_session(
        &mut self,
        session: &Session,
    ) -> Result<(Transaction<'_>, chat_db::ChatSessionRow)> {
        ensure!(rust_owned(&session.id), "session is not owned by Rust");
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = chat_db::read_session_row(&tx, &session.id)?.context("session not found")?;
        ensure!(row.epoch == session.epoch, "chat epoch changed");
        ensure!(!row.is_closed(), "chat is closed");
        Ok((tx, row))
    }

    /// At start no Rust chat has an agent yet, so one the journal still shows as active was cut
    /// off without settling: the host stopped or crashed. Node's `settleAllStranded` leaves Rust
    /// chats to this. Returns the chats settled; one that fails is skipped and reported.
    pub fn settle_stranded(&mut self, now: i64) -> Result<Vec<String>> {
        let ids: Vec<String> = self
            .0
            .prepare(
                "select session_id from chat_sessions_local
                  where status in ('starting', 'running', 'awaiting_input')",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut settled = Vec::new();
        for id in ids.into_iter().filter(|id| rust_owned(id)) {
            match self.settle_one(&id, now) {
                Ok(()) => settled.push(id),
                Err(error) => {
                    eprintln!("[chat-journal] could not settle {id}: {error:#}");
                    // As in Node, a journal that cannot be replayed still leaves the chat idle.
                    if let Err(error) = self.0.execute(
                        "update chat_sessions_local set status = 'idle', updated_at = ?1
                          where session_id = ?2 and status in ('starting', 'running', 'awaiting_input')",
                        params![now, id],
                    ) {
                        eprintln!("[chat-journal] could not mark {id} idle: {error:#}");
                    }
                }
            }
        }
        Ok(settled)
    }

    /// Node's `strandedEvents` with `HOST_STOPPED`: running tool calls are canceled, pending
    /// approvals go stale, running turns are interrupted, and the chat is idle. Prompts still
    /// queued stay queued, for the chat that resumes this one. An idle chat can have background
    /// work to settle.
    pub(crate) fn settle_one(&mut self, id: &str, now: i64) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut row) = chat_db::read_session_row(&tx, id)? else {
            return Ok(());
        };
        let active = matches!(
            row.status.as_str(),
            "starting" | "running" | "awaiting_input"
        );
        // The latest version of each item and turn, in the order each first appeared.
        let mut items: Vec<(String, Value)> = Vec::new();
        let mut turns: Vec<Value> = Vec::new();
        let mut seen: std::collections::HashMap<(bool, String), usize> = Default::default();
        let (mut session_active, mut tasks) = (false, false);
        {
            let mut events = tx.prepare(
                "select event_json from chat_journal where session_id = ?1 and epoch = ?2 order by seq",
            )?;
            let rows = events.query_map(params![row.session_id, row.epoch], |r| {
                r.get::<_, String>(0)
            })?;
            for text in rows {
                let event: Value = serde_json::from_str(&text?)?;
                match event["type"].as_str() {
                    Some("item") => {
                        let turn = event["turnId"].as_str().unwrap_or_default().to_owned();
                        let item = event["item"].clone();
                        let key = (true, item["id"].to_string());
                        match seen.get(&key) {
                            Some(&at) => items[at] = (turn, item),
                            None => {
                                seen.insert(key, items.len());
                                items.push((turn, item));
                            }
                        }
                    }
                    Some("turn") => {
                        let turn = event["turn"].clone();
                        let key = (false, turn["id"].to_string());
                        match seen.get(&key) {
                            Some(&at) => turns[at] = turn,
                            None => {
                                seen.insert(key, turns.len());
                                turns.push(turn);
                            }
                        }
                    }
                    Some("session") => {
                        session_active = matches!(
                            event["session"]["status"].as_str(),
                            Some("starting" | "running" | "awaiting_input")
                        );
                        if let Some(listed) = event["session"]["backgroundTasks"].as_array() {
                            tasks = !listed.is_empty();
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut settled = Vec::new();
        for (turn, mut item) in items {
            let status = item["status"].as_str();
            match item["kind"].as_str() {
                Some("tool_call") if status == Some("running") => {
                    cancel_running_tool(&mut item, now);
                }
                Some("approval_request") if status == Some("pending") => {
                    item["status"] = json!("stale");
                    item["completedAtMs"] = json!(now);
                }
                _ => continue,
            }
            settled.push(json!({"type":"item","turnId":turn,"item":item}));
        }
        for mut turn in turns.into_iter().filter(|turn| turn["status"] == "running") {
            turn["status"] = json!("interrupted");
            turn["completedAtMs"] = json!(now);
            turn["error"] = json!({
                "message":"Commands the agent was running were stopped.",
                "kind":"host_stopped"
            });
            settled.push(json!({"type":"turn","turn":turn}));
        }
        if session_active || tasks {
            let mut session = json!({"backgroundTasks":[],"awaitingBackground":false});
            if session_active {
                session["status"] = json!("idle");
            }
            settled.push(json!({"type":"session","session":session}));
        }
        if active {
            row.status = "idle".into();
        } else if settled.is_empty() {
            return Ok(());
        }
        if settled.is_empty() {
            tx.execute(
                "update chat_sessions_local set status = 'idle', updated_at = ?1
                  where session_id = ?2 and epoch = ?3",
                params![now, row.session_id, row.epoch],
            )?;
            tx.commit()?;
        } else {
            append_events(tx, &row, now, settled)?;
        }
        Ok(())
    }

    /// Node's `markSessionClosed`, for a chat Node made and no longer runs (7-r4). Nothing runs
    /// it, so a turn its row still shows as active is settled first instead of holding the close
    /// back. A chat no longer there closes as nothing, as in Node.
    pub(crate) fn close_node(&mut self, id: &str, now: i64, by_user: bool) -> Result<()> {
        ensure!(!rust_owned(id), "session is owned by Rust");
        ensure!(now > 0, "invalid chat close time");
        if let Err(error) = self.settle_one(id, now) {
            eprintln!("[chat-journal] could not settle {id}: {error:#}");
            // As in `settle_stranded`, a journal that cannot be replayed still leaves it idle.
            self.0.execute(
                "update chat_sessions_local set status = 'idle', updated_at = ?1
                  where session_id = ?2 and status in ('starting', 'running', 'awaiting_input')",
                params![now, id],
            )?;
        }
        self.0.execute(
            "update chat_sessions_local
                set closed_at = case when coalesce(closed_at, 0) = 0 then ?1 else closed_at end,
                    closed_by_user = closed_by_user or ?2
              where session_id = ?3",
            params![now, by_user, id],
        )?;
        Ok(())
    }

    pub fn close(&mut self, session: &Session, now: i64, by_user: bool) -> Result<()> {
        ensure!(rust_owned(&session.id), "session is not owned by Rust");
        ensure!(now > 0, "invalid chat close time");
        let rows = self.0.execute(
            "update chat_sessions_local
                set closed_at = case when coalesce(closed_at, 0) = 0 then ?1 else closed_at end,
                    closed_by_user = closed_by_user or ?2
              where session_id = ?3 and epoch = ?4 and status not in ('running', 'awaiting_input')",
            params![now, by_user, session.id, session.epoch],
        )?;
        ensure!(
            rows == 1,
            "chat session or epoch not found, or a turn is active"
        );
        Ok(())
    }
}

/// What a turn leaves behind besides its outcome.
#[derive(Default)]
pub(crate) struct TurnEnding {
    /// The reply segment still open at the end, and its text.
    pub(crate) item: String,
    pub(crate) text: String,
    pub(crate) started: Option<i64>,
    /// The agent's own ID for that reply.
    pub(crate) message: Option<String>,
    /// The agent answered the prompt, so after a failure the chat still takes the next one.
    pub(crate) alive: bool,
    /// The turn's `usage` and `sessionUsage`.
    pub(crate) usage: Map<String, Value>,
    /// A notice for a turn that did not fail.
    pub(crate) notice: Option<String>,
    /// Background work still waits for a person's answer.
    pub(crate) waiting: bool,
    /// Session fields that change with it, such as a usage limit.
    pub(crate) session: Map<String, Value>,
}

/// A chat's history up to a point, as events for another chat's journal.
#[derive(Default)]
pub(crate) struct Transcript {
    pub(crate) events: Vec<Value>,
    /// The agent's own ID for the last thing it said there.
    pub(crate) last_message: Option<String>,
    /// The point is inside a turn, so a copy cut there would keep what came after it.
    pub(crate) mid_turn: bool,
}

/// A prompt waiting for the chat's turn to end.
#[derive(Clone, Debug)]
pub(crate) struct QueuedPrompt {
    pub(crate) item: String,
    pub(crate) turn: String,
    pub(crate) client: String,
    pub(crate) content: Vec<Value>,
    pub(crate) queued_at: i64,
    /// Whether its turn gets a worktree snapshot. Not kept in the journal, so a prompt restored
    /// after a restart runs without one.
    pub(crate) snapshot: bool,
}

impl QueuedPrompt {
    pub(crate) fn new(client: &str, content: Vec<Value>, snapshot: bool, now: i64) -> Result<Self> {
        ensure!(!client.is_empty(), "missing prompt client ID");
        Ok(Self {
            item: js::random_uuid().context("could not mint item ID")?,
            turn: js::random_uuid().context("could not mint turn ID")?,
            client: client.to_owned(),
            content,
            queued_at: now,
            snapshot,
        })
    }
}

/// What the transcript keeps of a prompt: hidden text reaches only the agent.
fn shown(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .filter(|part| part["type"] != "text" || part["hidden"] != true)
        .cloned()
        .collect()
}

/// `getQueue` for a Rust chat: what waits, as the journal has it.
pub(crate) fn queue_state(
    conn: &rusqlite::Connection,
    row: &chat_db::ChatSessionRow,
) -> rusqlite::Result<Value> {
    let session = Session {
        id: row.session_id.clone(),
        epoch: row.epoch.clone(),
    };
    let prompts: Vec<Value> = queued_prompts(conn, &session)?
        .into_iter()
        .map(|prompt| {
            json!({"itemId":prompt.item,"clientId":prompt.client,"content":prompt.content,
                "fullContent":prompt.content,"queuedAtMs":prompt.queued_at})
        })
        .collect();
    let paused = last_session_state(conn, row)?.get("queuePaused") == Some(&Value::Bool(true));
    Ok(json!({"live":true,"paused":paused,"prompts":prompts}))
}

/// Prompts still queued at the end of a chat's journal, oldest first, as `deriveQueuedPrompts`.
fn queued_prompts(
    conn: &rusqlite::Connection,
    session: &Session,
) -> rusqlite::Result<std::collections::VecDeque<QueuedPrompt>> {
    let mut rows = conn.prepare(
        "select event_json from chat_journal
          where session_id = ?1 and epoch = ?2
            and json_extract(event_json, '$.item.kind') = 'user_message'
          order by seq",
    )?;
    let mut queued: Vec<QueuedPrompt> = Vec::new();
    for text in rows.query_map(params![session.id, session.epoch], |row| {
        row.get::<_, String>(0)
    })? {
        let event: Value = serde_json::from_str(&text?).unwrap_or_default();
        let item = &event["item"];
        let id = item["id"].as_str().unwrap_or_default();
        let at = queued.iter().position(|prompt| prompt.item == id);
        if item["queued"] != true {
            if let Some(at) = at {
                queued.remove(at);
            }
            continue;
        }
        let prompt = QueuedPrompt {
            item: id.to_owned(),
            turn: event["turnId"].as_str().unwrap_or_default().to_owned(),
            client: item["clientId"].as_str().unwrap_or_default().to_owned(),
            content: item["content"].as_array().cloned().unwrap_or_default(),
            queued_at: item["startedAtMs"].as_i64().unwrap_or_default(),
            snapshot: false,
        };
        match at {
            Some(at) => queued[at] = prompt,
            None => queued.push(prompt),
        }
    }
    queued.sort_by_key(|prompt| prompt.queued_at);
    Ok(queued.into())
}

fn merge_into(target: &mut Value, patch: &Value) {
    if let (Some(target), Some(patch)) = (target.as_object_mut(), patch.as_object()) {
        target.extend(patch.clone());
    }
}

fn last_turn(tx: &rusqlite::Connection, row: &chat_db::ChatSessionRow) -> Result<Option<Value>> {
    let event: Option<String> = tx
        .query_row(
            "select event_json from chat_journal where session_id=?1 and epoch=?2
              and json_extract(event_json,'$.type')='turn' order by seq desc limit 1",
            params![row.session_id, row.epoch],
            |event| event.get(0),
        )
        .optional()?;
    Ok(match event {
        Some(text) => Some(serde_json::from_str::<Value>(&text)?["turn"].take()),
        None => None,
    })
}

/// A chat between turns begins one. A question background work asked stays open meanwhile.
fn begin(row: &mut chat_db::ChatSessionRow) -> Result<()> {
    match row.status.as_str() {
        "idle" => row.status = "running".into(),
        "awaiting_input" => {}
        _ => anyhow::bail!("chat is not idle"),
    }
    Ok(())
}

fn cancel_running_tool(item: &mut Value, now: i64) {
    if item["kind"] != "tool_call" || item["status"] != "running" {
        return;
    }
    item["status"] = json!("canceled");
    item["completedAtMs"] = json!(now);
    if item["subagentStatus"] == "running" {
        item["subagentStatus"] = json!("stopped");
    }
}

fn session_event(row: &chat_db::ChatSessionRow) -> Value {
    let mut event = json!({"type":"session","session":{"status":row.status,"harness":row.harness}});
    if let Some(id) = &row.harness_session_id {
        event["session"]["harnessSessionId"] = json!(id);
    }
    event
}

/// The state in the chat's last session event, empty when it has none.
fn last_session_state(
    conn: &rusqlite::Connection,
    row: &chat_db::ChatSessionRow,
) -> rusqlite::Result<Map<String, Value>> {
    let event: Option<String> = conn
        .query_row(
            "select event_json from chat_journal
             where session_id = ?1 and epoch = ?2 and json_extract(event_json, '$.type') = 'session'
             order by seq desc limit 1",
            params![row.session_id, row.epoch],
            |r| r.get(0),
        )
        .optional()?;
    Ok(event
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|event| event["session"].as_object().cloned())
        .unwrap_or_default())
}

fn paused_by_person(state: &Map<String, Value>) -> bool {
    let set = |key: &str| state.get(key) == Some(&Value::Bool(true));
    set("queuePaused") && !set("queuePausedByShutdown")
}

fn append_events(
    tx: Transaction<'_>,
    row: &chat_db::ChatSessionRow,
    now: i64,
    events: Vec<Value>,
) -> Result<Vec<Value>> {
    let mut seq = chat_db::latest_seq(&tx, &row.session_id, &row.epoch)?;
    let mut envelopes = Vec::with_capacity(events.len());
    let mut last: Option<Map<String, Value>> = None;
    for mut event in events {
        // A session event replaces the whole state a reader holds, so the mode, model and
        // options the agent reported last are carried into every later one.
        if event["type"] == "session" {
            let mut state = match last.take() {
                Some(state) => state,
                None => last_session_state(&tx, row)?,
            };
            if let Some(fields) = event["session"].as_object() {
                state.extend(fields.clone());
            }
            // A null field is one the chat no longer has, such as a usage limit that passed.
            state.retain(|_, value| !value.is_null());
            event["session"] = Value::Object(state.clone());
            last = Some(state);
        }
        if event["type"] == "session"
            && let Some(title) = event["session"]["title"].as_str()
        {
            tx.execute(
                "update chat_sessions_local set title = ?1 where session_id = ?2 and epoch = ?3",
                params![title, row.session_id, row.epoch],
            )?;
        }
        seq = seq
            .checked_add(1)
            .filter(|seq| *seq <= 9_007_199_254_740_991)
            .context("chat sequence exhausted")?;
        tx.execute(
            "insert into chat_journal (session_id, epoch, seq, ts, event_json) values (?1, ?2, ?3, ?4, ?5)",
            params![row.session_id, row.epoch, i64::try_from(seq)?, now, serde_json::to_string(&event)?],
        )?;
        envelopes.push(json!({"v":1,"sessionId":row.session_id,"cursor":{"epoch":row.epoch,"seq":seq},"ts":now,"event":event}));
    }
    if !envelopes.is_empty() {
        tx.execute(
            "update chat_sessions_local set status=?1, harness_session_id=?2, updated_at=?3
             where session_id=?4 and epoch=?5",
            params![
                row.status,
                row.harness_session_id,
                now,
                row.session_id,
                row.epoch
            ],
        )?;
    }
    tx.commit()?;
    Ok(envelopes)
}
