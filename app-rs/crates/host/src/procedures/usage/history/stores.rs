//! The SQLite collectors of the usage history, phase 13 step 6-3d-3: OpenCode's `opencode.db`
//! (opencode-db.ts, opencode-rows.ts), Copilot's `session-store.db` (copilot.ts,
//! copilot-rows.ts), Devin's `sessions.db` (devin.ts, devin-rows.ts) and Hermes's `state.db`
//! (hermes.ts, hermes-rows.ts). Each database is opened read-only, as better-sqlite3 opens it
//! there (`readonly`, `fileMustExist`, its 5 s busy timeout), with the original's own SQL, so
//! only the usage fields leave SQLite and rows are read one at a time.
//!
//! Where the original's read throws (no file, a locked or corrupt database), the collector adds
//! no entries and counts nothing, though labels already set stay set, as there.

use std::collections::HashMap;
use std::time::Duration;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row, ToSql};
use serde_json::{Map, Value};

use super::collectors::{
    Contribution, first_defined, opencode_message_to_entry, parse_json, string_or, string_or_null,
};
use super::{Entry, Unreproduced, num};
use crate::procedures::usage::truthy;

pub(super) fn open(path: &str) -> Option<Connection> {
    // A given-up scan opens no more stores; its next file check ends it.
    super::stopped().ok()?;
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(Duration::from_secs(5)).ok()?;
    Some(conn)
}

/// A row as better-sqlite3 hands it to JavaScript: integers and reals as numbers, text as
/// strings. A blob, or text that is not UTF-8 (which V8 would decode with U+FFFD), goes to the
/// original.
fn cells(row: &Row<'_>, width: usize) -> Result<Vec<Value>, Unreproduced> {
    (0..width)
        .map(|i| match row.get_ref(i) {
            Ok(ValueRef::Null) => Ok(Value::Null),
            Ok(ValueRef::Integer(n)) => Ok(Value::from(n)),
            Ok(ValueRef::Real(f)) => serde_json::Number::from_f64(f)
                .map(Value::Number)
                .ok_or(Unreproduced("a real that is not finite")),
            Ok(ValueRef::Text(t)) => std::str::from_utf8(t)
                .map(|s| Value::String(s.to_owned()))
                .map_err(|_| Unreproduced("text that is not UTF-8")),
            _ => Err(Unreproduced("a column that is a blob")),
        })
        .collect()
}

/// Every row of `sql`, each handed to `each`; `Ok(false)` where SQLite fails, as the original's
/// read throws then.
fn each_row(
    conn: &Connection,
    sql: &str,
    params: &[&dyn ToSql],
    width: usize,
    mut each: impl FnMut(Vec<Value>) -> Result<(), Unreproduced>,
) -> Result<bool, Unreproduced> {
    let Ok(mut statement) = conn.prepare(sql) else {
        return Ok(false);
    };
    let Ok(mut rows) = statement.query(params) else {
        return Ok(false);
    };
    loop {
        match rows.next() {
            Ok(Some(row)) => each(cells(row, width)?)?,
            Ok(None) => return Ok(true),
            Err(_) => return Ok(false),
        }
    }
}

fn label(
    labels: &mut Map<String, Value>,
    session_id: &str,
    title: &Value,
) -> Result<(), Unreproduced> {
    if truthy(Some(title)) && !labels.contains_key(session_id) {
        labels.insert(
            session_id.to_owned(),
            Value::String(string_or(&[Some(title)], "")?),
        );
    }
    Ok(())
}

const OPENCODE_SQL: &str = "SELECT m.session_id,
        json_object(
          'role', 'assistant',
          'modelID', json_extract(m.data, '$.modelID'),
          'time', m.data -> '$.time',
          'path', json_object('cwd', json_extract(m.data, '$.path.cwd')),
          'cost', json_extract(m.data, '$.cost'),
          'tokens', m.data -> '$.tokens'
        ) AS data,
        s.directory, s.title
 FROM message m
 LEFT JOIN session s ON s.id = m.session_id
 WHERE m.time_created >= ?
   AND CASE WHEN json_valid(m.data)
         THEN json_extract(m.data, '$.role') = 'assistant'
       END";

/// `collectOpencodeDbEntries`: counts every row read.
pub(super) fn opencode(
    path: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let Some(conn) = open(path) else {
        return Ok(Contribution::default());
    };
    let mut out = Contribution::default();
    let mut rejected = false;
    let read = each_row(&conn, OPENCODE_SQL, &[&cutoff], 4, |row| {
        if rejected {
            return Ok(());
        }
        out.scanned += 1;
        if !truthy(Some(&row[1])) {
            return Ok(());
        }
        let Value::String(data) = &row[1] else {
            return Err(Unreproduced("message data that is not text"));
        };
        let Some(message) = parse_json(data)? else {
            return Ok(());
        };
        if message.is_null() {
            rejected = true;
            return Ok(());
        }
        let session_id = string_or_null(Some(&row[0]))?.unwrap_or_else(|| "unknown".into());
        let Some(mut e) = opencode_message_to_entry(&message, &session_id, cutoff)? else {
            return Ok(());
        };
        if e.cwd.as_deref().is_none_or(str::is_empty) && truthy(Some(&row[2])) {
            e.cwd = Some(string_or(&[Some(&row[2])], "")?);
        }
        label(labels, &session_id, &row[3])?;
        out.entries.push(e);
        Ok(())
    })?;
    if !read || rejected {
        return Ok(Contribution::default());
    }
    Ok(out)
}

const COPILOT_SQL: &str = "SELECT e.session_id, e.model, e.input_tokens, e.output_tokens,
        e.cache_read_tokens, e.cache_write_tokens, e.reasoning_tokens,
        e.created_at, s.cwd, s.summary
 FROM assistant_usage_events e
 LEFT JOIN sessions s ON s.id = e.session_id
 WHERE e.created_at >= datetime(? / 1000, 'unixepoch')";

/// `collectCopilotEntries`: 1 when the database was read.
pub(super) fn copilot(
    path: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let Some(conn) = open(path) else {
        return Ok(Contribution::default());
    };
    let mut entries = Vec::new();
    let mut thrown = false;
    let read = each_row(&conn, COPILOT_SQL, &[&cutoff], 10, |row| {
        if thrown {
            return Ok(());
        }
        // `parseUtcTimestamp`: SQLite's `datetime('now')`, UTC without a zone marker.
        let timestamp_ms = match &row[7] {
            v if !truthy(Some(v)) => 0.0,
            Value::String(raw) => {
                let iso = format!("{}Z", raw.replacen(' ', "T", 1));
                crate::js::parse_iso(&iso).ok_or(Unreproduced("a Copilot time that is not ISO"))?
                    as f64
            }
            // `raw.replace` on a number throws, and the catch returns 0.
            _ => {
                thrown = true;
                return Ok(());
            }
        };
        if timestamp_ms == 0.0 || timestamp_ms < cutoff {
            return Ok(());
        }
        let session_id = string_or_null(Some(&row[0]))?.unwrap_or_else(|| "unknown".into());
        label(labels, &session_id, &row[9])?;
        entries.push(Entry {
            agent: "copilot",
            model: string_or(&[Some(&row[1])], "unknown")?,
            timestamp_ms,
            cwd: string_or_null(Some(&row[8]))?,
            session_id,
            uncached_input: num(Some(&row[2])),
            cached_input: num(Some(&row[4])),
            cache_write_5m: num(Some(&row[5])),
            cache_write_1h: 0.0,
            output: num(Some(&row[3])),
            reasoning_output: num(Some(&row[6])),
            cost_usd: None,
        });
        Ok(())
    })?;
    if !read || thrown {
        return Ok(Contribution::default());
    }
    Ok(Contribution {
        entries,
        scanned: 1,
    })
}

const DEVIN_SQL: &str = "SELECT m.session_id, m.created_at,
        json_object(
          'message_id', json_extract(m.chat_message, '$.message_id'),
          'role', 'assistant',
          'metadata', json_object(
            'request_id', json_extract(m.chat_message, '$.metadata.request_id'),
            'generation_model', json_extract(m.chat_message, '$.metadata.generation_model'),
            'created_at', json_extract(m.chat_message, '$.metadata.created_at'),
            'metrics', json(json_extract(m.chat_message, '$.metadata.metrics'))
          )
        ) AS chat_message,
        s.working_directory, s.model, s.title
 FROM message_nodes m
 LEFT JOIN sessions s ON s.id = m.session_id
 WHERE m.created_at >= ?
   AND CASE WHEN json_valid(m.chat_message)
         THEN json_extract(m.chat_message, '$.role') = 'assistant'
              AND json_type(m.chat_message, '$.metadata.metrics') = 'object'
       END";

/// `collectDevinEntries`: 1 when the database was read. A message written twice (streamed and
/// committed) counts once, by `request_id`, else `message_id`.
pub(super) fn devin(
    path: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let Some(conn) = open(path) else {
        return Ok(Contribution::default());
    };
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let cutoff_seconds = (cutoff / 1000.0).floor() as i64;
    let read = each_row(&conn, DEVIN_SQL, &[&cutoff_seconds], 6, |row| {
        if !truthy(Some(&row[2])) {
            return Ok(());
        }
        let Value::String(text) = &row[2] else {
            return Err(Unreproduced("a chat message that is not text"));
        };
        let Some(message) = parse_json(text)? else {
            return Ok(());
        };
        let message = Some(&message);
        if super::get(message, "role").and_then(Value::as_str) != Some("assistant") {
            return Ok(());
        }
        let metadata = super::get(message, "metadata");
        let metrics = super::get(metadata, "metrics");
        if !truthy(metrics) {
            return Ok(());
        }
        let key = first_defined(&[
            super::get(metadata, "request_id"),
            super::get(message, "message_id"),
        ]);
        if truthy(key) {
            let key = string_or(&[key], "")?;
            if !seen.insert(key) {
                return Ok(());
            }
        }
        let iso = match first_defined(&[super::get(metadata, "created_at")]) {
            None => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(Value::String(s)) => Some(
                crate::js::parse_iso(s).ok_or(Unreproduced("a Devin time that is not ISO"))? as f64,
            ),
            Some(_) => return Err(Unreproduced("a Devin time that is not a string")),
        };
        let timestamp_ms = iso.unwrap_or_else(|| num(Some(&row[1])) * 1000.0);
        if timestamp_ms == 0.0 || timestamp_ms < cutoff {
            return Ok(());
        }
        let uncached_input = num(super::get(metrics, "input_tokens"));
        let cached_input = num(super::get(metrics, "cache_read_tokens"));
        let cache_write = num(super::get(metrics, "cache_creation_tokens"));
        let output = num(super::get(metrics, "output_tokens"));
        if uncached_input + cached_input + cache_write + output == 0.0 {
            return Ok(());
        }
        let session_id = string_or_null(Some(&row[0]))?.unwrap_or_else(|| "unknown".into());
        label(labels, &session_id, &row[5])?;
        entries.push(Entry {
            agent: "devin",
            model: string_or(
                &[super::get(metadata, "generation_model"), Some(&row[4])],
                "unknown",
            )?,
            timestamp_ms,
            cwd: string_or_null(Some(&row[3]))?,
            session_id,
            uncached_input,
            cached_input,
            cache_write_5m: cache_write,
            cache_write_1h: 0.0,
            output,
            reasoning_output: 0.0,
            cost_usd: None,
        });
        Ok(())
    })?;
    if !read {
        return Ok(Contribution::default());
    }
    Ok(Contribution {
        entries,
        scanned: 1,
    })
}

const ACTIVITY_AT: &str = "MAX(started_at, COALESCE(ended_at, 0), COALESCE(last_activity_at, 0))";

/// `readUsage`: input, output, cache read, cache write, reasoning, cost (the billed one, else the
/// estimate), from the seven columns starting at `at`.
fn read_usage(row: &[Value], at: usize) -> [f64; 6] {
    let n = |i: usize| num(Some(&row[at + i]));
    let actual = n(6);
    [
        n(0),
        n(1),
        n(2),
        n(3),
        n(4),
        if actual != 0.0 { actual } else { n(5) },
    ]
}

/// `collectHermesEntries` for one home: every per-model row, plus what of each session's totals
/// no per-model row covers. 1 when the database was read.
pub(super) fn hermes(
    home: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let Some(conn) = open(&super::collectors::join(&[home, "state.db"])) else {
        return Ok(Contribution::default());
    };
    let cutoff_seconds = (cutoff / 1000.0).floor() as i64;
    let mut has_model_usage = false;
    if !each_row(
        &conn,
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'session_model_usage'",
        &[],
        1,
        |_| {
            has_model_usage = true;
            Ok(())
        },
    )? {
        return Ok(Contribution::default());
    }
    // One read transaction, as the original takes, so both reads see the same totals.
    let Ok(transaction) = conn.unchecked_transaction() else {
        return Ok(Contribution::default());
    };
    let mut sessions: Vec<Vec<Value>> = Vec::new();
    let sql = format!(
        "SELECT id, model, cwd, title, {ACTIVITY_AT} AS activity_at,
                input_tokens, output_tokens, cache_read_tokens,
                cache_write_tokens, reasoning_tokens,
                estimated_cost_usd, actual_cost_usd
         FROM sessions
         WHERE {ACTIVITY_AT} >= ?"
    );
    if !each_row(&transaction, &sql, &[&cutoff_seconds], 12, |row| {
        sessions.push(row);
        Ok(())
    })? {
        return Ok(Contribution::default());
    }
    let mut model_rows: Vec<Vec<Value>> = Vec::new();
    if has_model_usage {
        let sql = format!(
            "SELECT session_id, model, last_seen,
                    input_tokens, output_tokens, cache_read_tokens,
                    cache_write_tokens, reasoning_tokens,
                    estimated_cost_usd, actual_cost_usd
             FROM session_model_usage
             WHERE session_id IN (
               SELECT id FROM sessions WHERE {ACTIVITY_AT} >= ?
             )"
        );
        if !each_row(&transaction, &sql, &[&cutoff_seconds], 10, |row| {
            model_rows.push(row);
            Ok(())
        })? {
            return Ok(Contribution::default());
        }
    }
    if transaction.commit().is_err() {
        return Ok(Contribution::default());
    }

    let id = |row: &[Value]| -> Result<String, Unreproduced> {
        match &row[0] {
            Value::String(s) => Ok(s.clone()),
            _ => Err(Unreproduced("a Hermes session id that is not text")),
        }
    };
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (i, session) in sessions.iter().enumerate() {
        by_id.insert(id(session)?, i);
    }
    let mut entries = Vec::new();
    let mut push = |session: &[Value],
                    model: &Value,
                    at: &Value,
                    usage: [f64; 6]|
     -> Result<(), Unreproduced> {
        let timestamp_ms = num(first_defined(&[Some(at), Some(&session[4])])) * 1000.0;
        if timestamp_ms == 0.0 || timestamp_ms < cutoff {
            return Ok(());
        }
        let [input, output, cache_read, cache_write, reasoning, spent] = usage;
        if input + cache_read + cache_write + output == 0.0 && spent == 0.0 {
            return Ok(());
        }
        let session_id = id(session)?;
        label(labels, &session_id, &session[3])?;
        entries.push(Entry {
            agent: "hermes",
            model: string_or(&[Some(model), Some(&session[1])], "unknown")?,
            timestamp_ms,
            cwd: string_or_null(Some(&session[2]))?,
            session_id,
            uncached_input: input,
            cached_input: cache_read,
            cache_write_5m: cache_write,
            cache_write_1h: 0.0,
            output,
            reasoning_output: output.min(reasoning),
            cost_usd: (spent > 0.0).then_some(spent),
        });
        Ok(())
    };
    let mut attributed: HashMap<String, [f64; 6]> = HashMap::new();
    for row in &model_rows {
        let Value::String(session_id) = &row[0] else {
            return Err(Unreproduced("a Hermes session id that is not text"));
        };
        let Some(&i) = by_id.get(session_id) else {
            continue;
        };
        let usage = read_usage(row, 3);
        let sum = attributed.entry(id(&sessions[i])?).or_insert([0.0; 6]);
        for (s, u) in sum.iter_mut().zip(usage) {
            *s += u;
        }
        push(&sessions[i], &row[1], &row[2], usage)?;
    }
    for session in &sessions {
        let covered = attributed.get(&id(session)?).copied().unwrap_or([0.0; 6]);
        let mut residual = read_usage(session, 5);
        for (r, c) in residual.iter_mut().zip(covered) {
            *r = (*r - c).max(0.0);
        }
        push(session, &session[1], &session[4], residual)?;
    }
    Ok(Contribution {
        entries,
        scanned: 1,
    })
}
