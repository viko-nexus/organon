//! Read-only access to `chat.db` (`chat_sessions_local` and `chat_journal`) for phase 20 step 2.
//!
//! Never creates or migrates `chat.db`: if the file does not exist yet on disk, reads return
//! `None` so `host-service` initializes it lazily on first use.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params, types::ValueRef};
use serde::Serialize;
use serde_json::{Map, Value, json};

const CHAT_DB_FILENAME: &str = "chat.db";
const DEFAULT_BOOTSTRAP_LIMIT: usize = 200;
const OUTLINE_TITLE_CHARS: usize = 200;
const MAX_JOURNAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionRow {
    pub session_id: String,
    pub scope_id: String,
    pub harness: String,
    pub harness_session_id: Option<String>,
    pub agent_config_id: Option<String>,
    pub agent_profile_id: Option<String>,
    pub epoch: String,
    pub status: String,
    pub title: Option<String>,
    pub queued_count: i64,
    pub updated_at: i64,
    pub closed_at: Option<i64>,
    pub closed_by_user: bool,
}

impl ChatSessionRow {
    pub fn is_closed(&self) -> bool {
        self.closed_at.is_some_and(|at| at > 0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Cursor {
    pub epoch: String,
    pub seq: u64,
}

#[derive(Debug)]
pub enum PageResult {
    Ok {
        envelopes: Vec<Value>,
        next_before: Option<Cursor>,
    },
    Reset,
}

#[derive(Debug)]
pub enum ReplayResult {
    Ok(Vec<Value>),
    Reset,
}

#[derive(Debug)]
pub struct SessionSnapshot {
    pub session: Option<Value>,
    /// The last agent session ID the journal names, which Node copies into the row.
    pub harness_session_id: Option<String>,
    pub turns: Vec<(String, Value)>,
    turn_index: HashMap<String, usize>,
    pub items: Vec<(String, Value)>,
    item_index: HashMap<String, usize>,
    pub cursor: Option<Cursor>,
}

impl SessionSnapshot {
    fn empty() -> Self {
        Self {
            session: None,
            harness_session_id: None,
            turns: Vec::new(),
            turn_index: HashMap::new(),
            items: Vec::new(),
            item_index: HashMap::new(),
            cursor: None,
        }
    }

    fn set_turn(&mut self, id: String, turn: Value) {
        if let Some(&idx) = self.turn_index.get(&id) {
            self.turns[idx].1 = turn;
        } else {
            let idx = self.turns.len();
            self.turn_index.insert(id.clone(), idx);
            self.turns.push((id, turn));
        }
    }

    fn set_item(&mut self, id: String, stored: Value) {
        if let Some(&idx) = self.item_index.get(&id) {
            self.items[idx].1 = stored;
        } else {
            let idx = self.items.len();
            self.item_index.insert(id.clone(), idx);
            self.items.push((id, stored));
        }
    }

    pub fn get_item(&self, id: &str) -> Option<&Value> {
        self.item_index.get(id).map(|&idx| &self.items[idx].1)
    }
}

/// Mirrors `SubagentItems` (`stream/subagentItems/subagentItems.ts`).
#[derive(Debug, Default)]
pub struct SubagentTree {
    parents: HashMap<String, String>,
    subagents: HashSet<String>,
}

impl SubagentTree {
    pub fn load(conn: &Connection, session_id: &str, epoch: &str) -> rusqlite::Result<Self> {
        let mut stmt = conn.prepare(
            "select event_json
               from chat_journal
              where session_id = ?1
                and epoch = ?2
                and (event_json like '%\"parentItemId\":%' or event_json like '%\"subagent\":true%')
              order by seq asc",
        )?;
        let rows = stmt.query_map(params![session_id, epoch], |row| row.get::<_, String>(0))?;
        let mut tree = Self::default();
        for raw in rows {
            let Ok(event) = serde_json::from_str::<Value>(&raw?) else {
                continue;
            };
            if event.get("type").and_then(Value::as_str) != Some("item") {
                continue;
            }
            let Some(item) = event.get("item") else {
                continue;
            };
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(parent) = item.get("parentItemId").and_then(Value::as_str)
                && !parent.is_empty()
            {
                tree.parents.insert(id.to_owned(), parent.to_owned());
            }
            if item.get("kind").and_then(Value::as_str) == Some("tool_call")
                && item.get("subagent").and_then(Value::as_bool) == Some(true)
            {
                tree.subagents.insert(id.to_owned());
            }
        }
        Ok(tree)
    }

    fn under_subagent(&self, item_id: &str) -> bool {
        let mut seen = HashSet::new();
        let mut current = Some(item_id);
        while let Some(id) = current {
            if !seen.insert(id) {
                break;
            }
            if self.subagents.contains(id) {
                return true;
            }
            current = self.parents.get(id).map(String::as_str);
        }
        false
    }

    fn is_nested(&self, item_id: &str) -> bool {
        self.parents
            .get(item_id)
            .is_some_and(|parent| self.under_subagent(parent))
    }

    pub fn hides_item(&self, item: &Value) -> bool {
        if item.get("kind").and_then(Value::as_str) == Some("approval_request") {
            return false;
        }
        item.get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| self.is_nested(id))
    }

    pub fn hidden_from_flat_view(&self, envelope: &Value) -> bool {
        let Some(event) = envelope.get("event") else {
            return false;
        };
        if event.get("type").and_then(Value::as_str) != Some("item") {
            return false;
        }
        event.get("item").is_some_and(|item| self.hides_item(item))
    }
}

pub fn chat_db_path(host_db_path: &Path) -> Option<PathBuf> {
    host_db_path.parent().map(|dir| dir.join(CHAT_DB_FILENAME))
}

/// Runs a read against `chat.db` off the async threads. Returns `None` when `chat.db` does not
/// exist yet or fails to open/query so the caller can fall back to `host-service`.
pub async fn read_chat_db<T: Send + 'static>(
    host_db_path: Option<&Path>,
    read: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
) -> Option<T> {
    let path = chat_db_path(host_db_path?)?;
    tokio::task::spawn_blocking(move || {
        let mut conn = crate::db::open_read_only(&path).ok()?;
        conn.busy_timeout(std::time::Duration::from_millis(250))
            .ok()?;
        let transaction = conn.transaction().ok()?;
        read(&transaction).ok()
    })
    .await
    .ok()
    .flatten()
}

fn read_bool(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<bool> {
    match row.get_ref(index)? {
        ValueRef::Integer(n) => Ok(n != 0),
        ValueRef::Text(s) => Ok(s.eq_ignore_ascii_case(b"true") || s == b"1"),
        _ => Ok(false),
    }
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatSessionRow> {
    Ok(ChatSessionRow {
        session_id: row.get(0)?,
        scope_id: row.get(1)?,
        harness: row.get(2)?,
        harness_session_id: row.get(3)?,
        agent_config_id: row.get(4)?,
        epoch: row.get(5)?,
        status: row.get(6)?,
        title: row.get(7)?,
        queued_count: row.get(8)?,
        updated_at: row.get(9)?,
        closed_at: row.get(10)?,
        closed_by_user: read_bool(row, 11)?,
        agent_profile_id: row.get(12)?,
    })
}

// The front door can read before Node has applied the additive chat migration.
fn agent_profile_column(conn: &Connection) -> rusqlite::Result<&'static str> {
    conn.query_row(
        "select exists(select 1 from pragma_table_info('chat_sessions_local') where name = 'agent_profile_id')",
        [],
        |row| row.get::<_, bool>(0),
    ).map(|exists| if exists { "agent_profile_id" } else { "null" })
}

pub fn read_session_row(
    conn: &Connection,
    session_id: &str,
) -> rusqlite::Result<Option<ChatSessionRow>> {
    let profile = agent_profile_column(conn)?;
    conn.query_row(
        &format!(
            "select session_id, scope_id, harness, harness_session_id, agent_config_id,
                epoch, status, title, queued_count, updated_at, closed_at, closed_by_user, {profile}
           from chat_sessions_local
          where session_id = ?1"
        ),
        [session_id],
        row_to_session,
    )
    .optional()
}

/// How many of a configuration's newest chats `last_live_options` looks through.
const LIVE_OPTIONS_CHATS: usize = 20;

/// The select options an agent last reported in a chat on this configuration, as the chat's
/// session state keeps them (phase 23 step 1): a picker shows them before any agent starts. With
/// `account`, only chats pinned to that login count; without it, only chats on no pinned login,
/// since another login's plan can offer other models. `default_harness` is set when the
/// configuration is its preset's default: chats on it that named no configuration (NULL) count.
/// With `by_login`, `account` matches the login a chat ran on, pinned or not; a chat that
/// recorded none matches only by its pin. `None` before the first live start.
pub fn last_live_options(
    conn: &Connection,
    agent_config_id: &str,
    default_harness: Option<&str>,
    account: Option<&str>,
    by_login: bool,
) -> rusqlite::Result<Option<Value>> {
    let mut statement = conn.prepare(
        "select s.updated_at,
                (select j.event_json from chat_journal j
                  where j.session_id = s.session_id and j.epoch = s.epoch
                    and json_extract(j.event_json, '$.type') = 'session'
                  order by j.seq desc limit 1)
           from chat_sessions_local s
          where s.agent_config_id = ?1
             or (?2 is not null and s.agent_config_id is null and s.harness = ?2)
          order by s.updated_at desc
          limit ?3",
    )?;
    let mut rows = statement.query(params![
        agent_config_id,
        default_harness,
        LIVE_OPTIONS_CHATS as i64
    ])?;
    while let Some(row) = rows.next()? {
        let Some(text) = row.get::<_, Option<String>>(1)? else {
            continue;
        };
        let Ok(mut event) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let session = &mut event["session"];
        let pinned = session["pinned"] == true || session["account"].is_string();
        let fits = match account {
            Some(login) if by_login => match session["login"].as_str() {
                Some(ran_on) => ran_on == login,
                None => session["account"].as_str() == Some(login),
            },
            Some(login) => session["account"].as_str() == Some(login),
            None => !pinned,
        };
        if !fits {
            continue;
        }
        if session["configOptions"]
            .as_array()
            .is_some_and(|options| !options.is_empty())
        {
            return Ok(Some(json!({
                "configOptions": session["configOptions"].take(),
                "updatedAt": row.get::<_, Option<i64>>(0)?,
            })));
        }
    }
    Ok(None)
}

pub fn list_sessions(
    conn: &Connection,
    scope_id: Option<&str>,
    query: Option<&str>,
    limit: usize,
) -> rusqlite::Result<Vec<ChatSessionRow>> {
    let profile = agent_profile_column(conn)?;
    let sql_base = format!("select session_id, scope_id, harness, harness_session_id, agent_config_id,
                           epoch, status, title, queued_count, updated_at, closed_at, closed_by_user, {profile}
                      from chat_sessions_local");
    let where_scope = if scope_id.is_some() {
        "where scope_id = ?1"
    } else {
        ""
    };
    let mut stmt = conn.prepare(&format!(
        "{sql_base} {where_scope} order by updated_at desc"
    ))?;
    let mapped = stmt.query_map(rusqlite::params_from_iter(scope_id), row_to_session)?;
    let needle = query
        .map(crate::js::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase);
    mapped
        .filter(|row| match (row, &needle) {
            (Ok(row), Some(needle)) => row
                .title
                .as_ref()
                .is_some_and(|title| title.to_lowercase().contains(needle)),
            _ => true,
        })
        .take(limit)
        .collect()
}

pub fn latest_seq(conn: &Connection, session_id: &str, epoch: &str) -> rusqlite::Result<u64> {
    let val: Option<i64> = conn.query_row(
        "select max(seq) from chat_journal where session_id = ?1 and epoch = ?2",
        params![session_id, epoch],
        |row| row.get(0),
    )?;
    Ok(val.and_then(|v| u64::try_from(v).ok()).unwrap_or(0))
}

fn nonempty_string(value: &Value, key: &str) -> bool {
    value
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
}

fn valid_durable_event(event: &Value) -> bool {
    let Some(kind) = event.get("type").and_then(Value::as_str) else {
        return false;
    };
    match kind {
        "item" => {
            event
                .get("turnId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
                && event.get("item").is_some_and(|item| {
                    nonempty_string(item, "id")
                        && nonempty_string(item, "kind")
                        && item.get("startedAtMs").is_some_and(Value::is_number)
                        && item
                            .get("parentItemId")
                            .is_none_or(|v| v.as_str().is_some_and(|p| !p.is_empty()))
                        && item.get("completedAtMs").is_none_or(Value::is_number)
                })
        }
        "turn" => event.get("turn").is_some_and(|turn| {
            nonempty_string(turn, "id")
                && turn.get("startedAtMs").is_some_and(Value::is_number)
                && matches!(
                    turn.get("status").and_then(Value::as_str),
                    Some("running" | "completed" | "failed" | "interrupted")
                )
        }),
        "session" => event.get("session").is_some_and(|s| {
            nonempty_string(s, "harness")
                && matches!(
                    s.get("status").and_then(Value::as_str),
                    Some(
                        "starting"
                            | "running"
                            | "awaiting_input"
                            | "idle"
                            | "not_loaded"
                            | "offline"
                            | "dead"
                    )
                )
        }),
        _ => false,
    }
}

fn parse_journal_row(
    session_id: &str,
    epoch: &str,
    seq: i64,
    ts: i64,
    event_json: &str,
) -> Option<Value> {
    let seq_u64 = u64::try_from(seq).ok()?;
    let event: Value = serde_json::from_str(event_json).ok()?;
    if session_id.is_empty()
        || epoch.is_empty()
        || seq_u64 > 9_007_199_254_740_991
        || !valid_durable_event(&event)
    {
        return None;
    }
    Some(json!({
        "v": 1,
        "sessionId": session_id,
        "cursor": { "epoch": epoch, "seq": seq_u64 },
        "ts": ts,
        "event": event,
    }))
}

pub fn read_page(
    conn: &Connection,
    session_id: &str,
    before: Option<&Cursor>,
    limit: usize,
) -> rusqlite::Result<PageResult> {
    let Some(session) = read_session_row(conn, session_id)? else {
        return Ok(PageResult::Reset);
    };
    if let Some(before) = before {
        if session.epoch != before.epoch {
            return Ok(PageResult::Reset);
        }
        let last = latest_seq(conn, session_id, &session.epoch)?;
        if before.seq > last {
            return Ok(PageResult::Reset);
        }
    }
    if limit == 0 {
        return Ok(PageResult::Ok {
            envelopes: Vec::new(),
            next_before: None,
        });
    }

    let mut stmt = conn.prepare(
        "select seq, ts, event_json from chat_journal
          where session_id = ?1 and epoch = ?2 and (?3 is null or seq < ?3)
          order by seq desc limit ?4",
    )?;
    let mut rows = stmt.query(params![
        session_id,
        session.epoch,
        before.map(|cursor| cursor.seq as i64),
        limit as i64 + 1,
    ])?;
    let mut envelopes = Vec::new();
    let mut bytes = 0;
    while envelopes.len() < limit {
        let Some(row) = rows.next()? else { break };
        let raw: &str = row
            .get_ref(2)?
            .as_str()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        bytes += raw.len();
        if bytes > MAX_JOURNAL_BYTES {
            return Ok(PageResult::Reset);
        }
        let Some(envelope) =
            parse_journal_row(session_id, &session.epoch, row.get(0)?, row.get(1)?, raw)
        else {
            return Ok(PageResult::Reset);
        };
        envelopes.push(envelope);
    }
    let next_before = if rows.next()?.is_some() {
        envelopes
            .last()
            .and_then(|v| serde_json::from_value(v["cursor"].clone()).ok())
    } else {
        None
    };
    envelopes.reverse();

    Ok(PageResult::Ok {
        envelopes,
        next_before,
    })
}

pub fn read_since(
    conn: &Connection,
    session_id: &str,
    cursor: &Cursor,
) -> rusqlite::Result<ReplayResult> {
    let Some(session) = read_session_row(conn, session_id)? else {
        return Ok(ReplayResult::Reset);
    };
    if session.epoch != cursor.epoch {
        return Ok(ReplayResult::Reset);
    }
    let last = latest_seq(conn, session_id, &session.epoch)?;
    if last == 0 && cursor.seq > 0 {
        return Ok(ReplayResult::Reset);
    }
    if cursor.seq > last {
        return Ok(ReplayResult::Reset);
    }

    let since_seq = i64::try_from(cursor.seq).unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        "select seq, ts, event_json
           from chat_journal
          where session_id = ?1 and epoch = ?2 and seq > ?3
          order by seq asc",
    )?;
    let mut rows = stmt.query(params![session_id, &session.epoch, since_seq])?;
    let mut envelopes = Vec::new();
    let mut bytes = 0;
    while let Some(row) = rows.next()? {
        let event_json: String = row.get(2)?;
        bytes += event_json.len();
        // Keep replay buffers bounded; large journals still use Node's existing path.
        if bytes > MAX_JOURNAL_BYTES {
            return Ok(ReplayResult::Reset);
        }
        let Some(envelope) = parse_journal_row(
            session_id,
            &session.epoch,
            row.get(0)?,
            row.get(1)?,
            &event_json,
        ) else {
            return Ok(ReplayResult::Reset);
        };
        envelopes.push(envelope);
    }
    Ok(ReplayResult::Ok(envelopes))
}

pub fn reduce_envelopes(envelopes: &[Value]) -> SessionSnapshot {
    let mut snapshot = SessionSnapshot::empty();
    for envelope in envelopes {
        if !reduce_one(&mut snapshot, envelope) {
            break;
        }
    }
    snapshot
}

/// The whole journal of `session_id`'s epoch, reduced row by row. Unlike a replay it has no size
/// cap: a snapshot holds each item once, however many updates the journal wrote for it.
pub fn reduce_journal(
    conn: &Connection,
    session_id: &str,
    epoch: &str,
) -> rusqlite::Result<Option<SessionSnapshot>> {
    let mut stmt = conn.prepare(
        "select seq, ts, event_json
           from chat_journal
          where session_id = ?1 and epoch = ?2
          order by seq asc",
    )?;
    let mut rows = stmt.query(params![session_id, epoch])?;
    let mut snapshot = SessionSnapshot::empty();
    while let Some(row) = rows.next()? {
        let event_json: String = row.get(2)?;
        let Some(envelope) =
            parse_journal_row(session_id, epoch, row.get(0)?, row.get(1)?, &event_json)
        else {
            return Ok(None);
        };
        if !reduce_one(&mut snapshot, &envelope) {
            break;
        }
    }
    Ok(Some(snapshot))
}

/// Adds one envelope to `snapshot`. False when it belongs to another epoch, which ends the read.
fn reduce_one(snapshot: &mut SessionSnapshot, envelope: &Value) -> bool {
    let Some(cursor_val) = envelope.get("cursor") else {
        return true;
    };
    let Some(epoch) = cursor_val.get("epoch").and_then(Value::as_str) else {
        return true;
    };
    let Some(seq) = cursor_val.get("seq").and_then(Value::as_u64) else {
        return true;
    };
    if let Some(prev) = &snapshot.cursor
        && prev.epoch != epoch
    {
        return false;
    }
    if let Some(event) = envelope.get("event") {
        match event.get("type").and_then(Value::as_str) {
            Some("item") => {
                if let (Some(item), Some(turn_id)) = (
                    event.get("item"),
                    event.get("turnId").and_then(Value::as_str),
                ) && let Some(id) = item.get("id").and_then(Value::as_str)
                {
                    snapshot.set_item(id.to_owned(), json!({ "item": item, "turnId": turn_id }));
                }
            }
            Some("turn") => {
                if let Some(turn) = event.get("turn")
                    && let Some(id) = turn.get("id").and_then(Value::as_str)
                {
                    snapshot.set_turn(id.to_owned(), turn.clone());
                }
            }
            Some("session") => {
                if let Some(session) = event.get("session") {
                    if let Some(id) = session.get("harnessSessionId").and_then(Value::as_str) {
                        snapshot.harness_session_id = Some(id.to_owned());
                    }
                    snapshot.session = Some(session.clone());
                }
            }
            _ => {}
        }
    }
    if snapshot.cursor.as_ref().is_none_or(|c| seq > c.seq) {
        snapshot.cursor = Some(Cursor {
            epoch: epoch.to_owned(),
            seq,
        });
    }
    true
}

fn truncate_utf16(title: &str, max_units: usize) -> Option<String> {
    let mut units = 0;
    let mut byte_end = 0;
    let mut exceeded = false;
    for ch in title.chars() {
        let len = ch.len_utf16();
        if units + len > max_units {
            exceeded = true;
            break;
        }
        units += len;
        byte_end += ch.len_utf8();
    }
    if !exceeded {
        return Some(title.to_owned());
    }
    // An unpaired UTF-16 surrogate cannot be represented in a Rust string.
    (units == max_units).then(|| format!("{}…", &title[..byte_end]))
}

fn outline_tool_call(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let mut out = Map::new();
    for (k, v) in obj {
        if k == "rawInput" || k == "rawOutput" {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    let title = obj.get("title")?.as_str()?;
    out.insert(
        "title".into(),
        Value::String(truncate_utf16(title, OUTLINE_TITLE_CHARS)?),
    );
    out.insert("content".into(), Value::Array(Vec::new()));
    out.insert("bodyOmitted".into(), Value::Bool(true));
    Some(Value::Object(out))
}

pub fn outline_snapshot(
    snapshot: &SessionSnapshot,
    tree: &SubagentTree,
    nested_subagents: bool,
) -> Option<Value> {
    let turns: Vec<Value> = snapshot.turns.iter().map(|(_, t)| t.clone()).collect();
    let mut items = Vec::new();
    for (_, stored) in &snapshot.items {
        let Some(item) = stored.get("item") else {
            continue;
        };
        let outlined = if item.get("kind").and_then(Value::as_str) == Some("tool_call") {
            let Some(turn_id) = stored.get("turnId") else {
                continue;
            };
            json!({
                "item": outline_tool_call(item)?,
                "turnId": turn_id,
            })
        } else {
            stored.clone()
        };
        let Some(outlined_item) = outlined.get("item") else {
            continue;
        };
        if !nested_subagents && tree.hides_item(outlined_item) {
            continue;
        }
        items.push(outlined);
    }
    Some(json!({
        "session": snapshot.session,
        "turns": turns,
        "items": items,
        "cursor": snapshot.cursor,
    }))
}

pub fn item_bodies(
    snapshot: &SessionSnapshot,
    tree: &SubagentTree,
    item_ids: &[String],
    nested_subagents: bool,
) -> Vec<Value> {
    let mut out = Vec::new();
    for id in item_ids {
        let Some(stored) = snapshot.get_item(id) else {
            continue;
        };
        let Some(item) = stored.get("item") else {
            continue;
        };
        if !nested_subagents && tree.hides_item(item) {
            continue;
        }
        out.push(stored.clone());
    }
    out
}

pub fn last_error_notice(snapshot: &SessionSnapshot) -> Option<String> {
    let mut latest: Option<(f64, String)> = None;
    for (_, stored) in &snapshot.items {
        let Some(item) = stored.get("item") else {
            continue;
        };
        if item.get("kind").and_then(Value::as_str) != Some("notice") {
            continue;
        }
        if item.get("noticeKind").and_then(Value::as_str) != Some("error") {
            continue;
        }
        let Some(text) = item
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(started_at) = item.get("startedAtMs").and_then(Value::as_f64) else {
            continue;
        };
        if latest.as_ref().is_none_or(|(at, _)| started_at >= *at) {
            latest = Some((started_at, text.to_owned()));
        }
    }
    latest.map(|(_, text)| text)
}

pub fn parse_cursor(raw: &str) -> Option<Cursor> {
    let split_at = raw.rfind(':')?;
    if split_at == 0 {
        return None;
    }
    let epoch = &raw[..split_at];
    let seq_str = &raw[split_at + 1..];
    if epoch.is_empty() || seq_str.is_empty() || !seq_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seq = seq_str.parse::<u64>().ok()?;
    Some(Cursor {
        epoch: epoch.to_owned(),
        seq,
    })
}

/// Open sessions and exceptional replay results stay with Node's subscription hub.
pub fn replay_closed_stream(
    conn: &Connection,
    session_id: &str,
    since: Option<&Cursor>,
    nested_subagents: bool,
) -> rusqlite::Result<Option<Vec<Value>>> {
    let Some(session) = read_session_row(conn, session_id)?.filter(ChatSessionRow::is_closed)
    else {
        return Ok(None);
    };
    let mut envelopes = match since {
        Some(cursor) => match read_since(conn, session_id, cursor)? {
            ReplayResult::Ok(envelopes) => envelopes,
            ReplayResult::Reset => return Ok(None),
        },
        None => match read_page(conn, session_id, None, DEFAULT_BOOTSTRAP_LIMIT)? {
            PageResult::Ok { envelopes, .. } => envelopes,
            PageResult::Reset => return Ok(None),
        },
    };
    if !nested_subagents {
        let tree = SubagentTree::load(conn, session_id, &session.epoch)?;
        envelopes.retain(|env| !tree.hidden_from_flat_view(env));
    }
    Ok(Some(envelopes))
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn chat_profile_binding_is_read_when_present_without_breaking_old_rows() -> rusqlite::Result<()>
    {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer); insert into chat_sessions_local values ('session','w','agy-acp',null,null,'epoch','idle',null,0,1,null,0)")?;
        let before = read_session_row(&conn, "session")?.unwrap();
        assert_eq!(before.agent_profile_id, None);
        // As Node's row, which always has the field.
        assert_eq!(
            serde_json::to_value(before).unwrap().get("agentProfileId"),
            Some(&Value::Null)
        );
        conn.execute_batch(include_str!(
            "../chat-migrations/0006_session_agent_profile.sql"
        ))?;
        conn.execute(
            "update chat_sessions_local set agent_profile_id = 'profile-a'",
            [],
        )?;
        let after = list_sessions(&conn, None, None, 1)?.pop().unwrap();
        assert_eq!(after.agent_profile_id.as_deref(), Some("profile-a"));
        assert_eq!(
            serde_json::to_value(after).unwrap()["agentProfileId"],
            "profile-a"
        );
        Ok(())
    }
}

#[cfg(test)]
mod journal_tests {
    use super::*;

    #[test]
    fn a_configuration_shows_the_options_its_newest_chat_reported() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
             create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);
             insert into chat_sessions_local values
               ('old','w','claude-acp',null,'cfg','e','idle',null,0,1,null,0),
               ('pinned','w','claude-acp',null,'cfg','e','idle',null,0,2,null,0),
               ('bare','w','claude-acp',null,'cfg','e','idle',null,0,3,null,0),
               ('other','w','claude-acp',null,'cfg-2','e','idle',null,0,4,null,0),
               ('nameless','w','claude-acp',null,null,'e','idle',null,0,5,null,0),
               ('codex','w','codex-acp',null,null,'e','idle',null,0,6,null,0)",
        )?;
        let model = |label: &str| json!([{"id":"model","label":"Model","category":"model","options":[{"id":"default","label":label}]}]);
        let session = |state: Value| json!({"type":"session","session":state});
        let events = [
            ("old", 1, session(json!({"configOptions":model("Older")}))),
            ("old", 2, json!({"type":"item","item":{}})),
            (
                "pinned",
                1,
                session(json!({"configOptions":model("Stale")})),
            ),
            (
                "pinned",
                2,
                session(json!({"account":"login-b","pinned":true,"configOptions":model("Pinned")})),
            ),
            // A chat that never reported options is passed over.
            ("bare", 1, session(json!({"status":"idle"}))),
            ("other", 1, session(json!({"configOptions":model("Other")}))),
            // Chats on a default configuration, which store no configuration id.
            (
                "nameless",
                1,
                session(json!({"configOptions":model("Default")})),
            ),
            ("codex", 1, session(json!({"configOptions":model("Codex")}))),
        ];
        for (chat, seq, event) in events {
            conn.execute(
                "insert into chat_journal values (?1, 'e', ?2, 1, ?3)",
                params![chat, seq, event.to_string()],
            )?;
        }
        let label = |found: Option<Value>| {
            found.map(|found| found["configOptions"][0]["options"][0]["label"].clone())
        };
        // Without a login, a chat pinned to one is passed over: its plan can offer other models.
        let newest = last_live_options(&conn, "cfg", None, None, false)?;
        assert_eq!(newest.as_ref().unwrap()["updatedAt"], 1);
        assert_eq!(label(newest), Some(json!("Older")));
        assert_eq!(
            label(last_live_options(
                &conn,
                "cfg",
                None,
                Some("login-b"),
                false
            )?),
            Some(json!("Pinned"))
        );
        assert_eq!(
            last_live_options(&conn, "cfg", None, Some("login-c"), false)?,
            None
        );
        assert_eq!(
            label(last_live_options(&conn, "cfg-2", None, None, false)?),
            Some(json!("Other"))
        );
        // The default configuration also finds the chats that named none, of its own harness.
        assert_eq!(
            label(last_live_options(
                &conn,
                "cfg-2",
                Some("claude-acp"),
                None,
                false
            )?),
            Some(json!("Default"))
        );
        assert_eq!(
            label(last_live_options(
                &conn,
                "codex-default",
                Some("codex-acp"),
                None,
                false
            )?),
            Some(json!("Codex"))
        );
        assert_eq!(last_live_options(&conn, "none", None, None, false)?, None);
        Ok(())
    }

    #[test]
    fn by_login_a_chat_counts_for_the_login_it_ran_on() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
             create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);
             insert into chat_sessions_local values
               ('unknown','w','claude-acp',null,'cfg','e','idle',null,0,1,null,0),
               ('old-pin','w','claude-acp',null,'cfg','e','idle',null,0,2,null,0),
               ('ran-on-a','w','claude-acp',null,'cfg','e','idle',null,0,3,null,0)",
        )?;
        let model = |label: &str| json!([{"id":"model","category":"model","options":[{"id":"default","label":label}]}]);
        for (chat, state) in [
            ("unknown", json!({"configOptions":model("Unknown")})),
            (
                "old-pin",
                json!({"account":"login-b","pinned":true,"configOptions":model("B")}),
            ),
            (
                "ran-on-a",
                json!({"login":"login-a","account":null,"pinned":false,"configOptions":model("A")}),
            ),
        ] {
            conn.execute(
                "insert into chat_journal values (?1, 'e', 1, 1, ?2)",
                params![chat, json!({"type":"session","session":state}).to_string()],
            )?;
        }
        let label = |account: Option<&str>, by_login: bool| {
            last_live_options(&conn, "cfg", None, account, by_login).map(|found| {
                found.map(|found| found["configOptions"][0]["options"][0]["label"].clone())
            })
        };
        assert_eq!(label(Some("login-a"), true)?, Some(json!("A")));
        // A chat from before the login was recorded still counts by its pin.
        assert_eq!(label(Some("login-b"), true)?, Some(json!("B")));
        // A chat with no login recorded counts only when no login is asked for.
        assert_eq!(label(Some("login-c"), true)?, None);
        assert_eq!(label(None, true)?, Some(json!("A")));
        // Without the flag, only the pin counts, as before.
        assert_eq!(label(Some("login-a"), false)?, None);
        Ok(())
    }

    #[test]
    fn a_journal_past_the_replay_cap_still_reduces_to_its_session() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
             create table chat_sessions_local (session_id text, scope_id text, harness text, harness_session_id text, agent_config_id text, epoch text, status text, title text, queued_count integer, updated_at integer, closed_at integer, closed_by_user integer);
             insert into chat_sessions_local values ('s','w','claude-acp',null,null,'e','idle',null,0,1,null,0)",
        )?;
        let text = "x".repeat(1024 * 1024);
        let mut events =
            vec![json!({"type":"session","session":{"harness":"claude-acp","status":"running"}})];
        for _ in 0..17 {
            events.push(json!({"type":"item","turnId":"t","item":{"id":"i","kind":"message","startedAtMs":1,"text":text}}));
        }
        events.push(json!({"type":"session","session":{"harness":"claude-acp","status":"idle"}}));
        for (seq, event) in events.iter().enumerate() {
            conn.execute(
                "insert into chat_journal values ('s', 'e', ?1, 1, ?2)",
                params![seq as i64 + 1, event.to_string()],
            )?;
        }
        // A replay over the wire stays bounded.
        assert!(matches!(
            read_since(
                &conn,
                "s",
                &Cursor {
                    epoch: "e".into(),
                    seq: 0
                }
            )?,
            ReplayResult::Reset
        ));
        let snapshot = reduce_journal(&conn, "s", "e")?.expect("a snapshot");
        assert_eq!(snapshot.session.unwrap()["status"], "idle");
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.cursor.unwrap().seq, 19);
        conn.execute(
            "insert into chat_journal values ('s', 'e', 20, 1, '{}')",
            [],
        )?;
        assert!(
            reduce_journal(&conn, "s", "e")?.is_none(),
            "a broken row is not skipped"
        );
        Ok(())
    }
}
