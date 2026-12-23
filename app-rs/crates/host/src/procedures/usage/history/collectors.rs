//! The other agents' half of `collectUsageEntries` (history/entries.ts), phase 13 step 6-3d-3:
//! the file-based collectors of agy.ts, grok.ts, opencode.ts (its JSON tree), pi.ts (pi and
//! omp), fx.ts and muse.ts, in the original's collector order with the SQLite ones in
//! [`super::stores`], and Cursor's last ([`super::cursor`], its events fetched beforehand).
//!
//! The original runs these collectors concurrently and keeps each one's entries in its own
//! array, joined in collector order; here they run one after another, which gives the same
//! entries. Its synchronous ones (Copilot, Devin, Hermes) finish inside `collectors.map` before
//! any other collector passes its first `await`, so they run first here too; the rest set
//! their session labels in whatever order their reads finish there, and in collector order
//! here, which differs only for a session id two agents share. Where a collector's code throws outside its own `try` (a rejected promise), it adds
//! nothing, as `Promise.allSettled` drops it.

use serde_json::{Map, Value};

use super::{
    Entry, Flow, Sources, Unreproduced, collect_log_files, content_text, entry_timestamp,
    for_each_line, get, lone_surrogate_in, num, parse_line, session_id_for_file, to_session_label,
};
use crate::procedures::usage::truthy;
use crate::{js, node_path};

/// The most a whole JSON file read here may hold; the original reads any size.
const MAX_JSON_FILE_BYTES: u64 = super::MAX_LINE_LENGTH as u64;
const MAX_GROK_SESSION_DIRS: usize = 4096;

/// What one collector adds: its entries and the files (or rows) it counts as scanned.
#[derive(Default)]
pub(super) struct Contribution {
    pub entries: Vec<Entry>,
    pub scanned: usize,
}

/// The collectors after Claude and Codex, in the original's order.
pub(super) fn collect(
    sources: &Sources<'_>,
    days: f64,
    cutoff: f64,
    now: f64,
    cwd_candidates: &[String],
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let home = sources.home;
    let env = sources.env;
    let data_home = match env.xdg_data_home.as_deref() {
        Some(dir) => absolute(dir.to_owned())?,
        None => join(&[home, ".local", "share"]),
    };
    // The synchronous collectors first, as the original's labels see them; their entries still
    // join in collector order.
    let mut stores = vec![
        super::stores::copilot(
            &join(&[home, ".copilot", "session-store.db"]),
            cutoff,
            labels,
        )?,
        super::stores::devin(
            &join(&[&data_home, "devin", "cli", "sessions.db"]),
            cutoff,
            labels,
        )?,
    ];
    for hermes_home in hermes_homes(home, env.hermes_home.as_deref())? {
        stores.push(super::stores::hermes(&hermes_home, cutoff, labels)?);
    }
    let mut parts = vec![agy(home, cutoff, labels)?];
    for grok_home in grok_homes(home, env.grok_home.as_deref())? {
        parts.push(grok(&grok_home, cutoff, now, labels)?);
    }
    parts.push(opencode(&join(&[&data_home, "opencode"]), cutoff, labels)?);
    for agent in ["pi", "omp"] {
        let root = join(&[home, &format!(".{agent}"), "agent", "sessions"]);
        parts.push(pi(agent, &root, days, cutoff, now, labels)?);
    }
    parts.push(fx(&join(&[home, ".fx", "sessions"]), cutoff)?);
    parts.push(muse(
        &join(&[&data_home, "muse", "sessions"]),
        days,
        cutoff,
        now,
        labels,
    )?);
    parts.extend(stores);
    let mut all = Contribution::default();
    for part in parts {
        all.entries.extend(part.entries);
        all.scanned += part.scanned;
    }
    if let Some(events) = (sources.cursor_events)()? {
        all.entries.extend(super::cursor::entries(
            &events,
            cutoff,
            home,
            cwd_candidates,
            labels,
        )?);
    }
    Ok(all)
}

pub(super) fn join(parts: &[&str]) -> String {
    node_path::join(parts)
}

/// A path the original would resolve against its own working directory goes to it.
fn absolute(path: String) -> Result<String, Unreproduced> {
    if node_path::is_absolute(&path) {
        Ok(path)
    } else {
        Err(Unreproduced("a relative agent data folder"))
    }
}

/// `readdir(dir)` (with `withFileTypes` and `isDirectory()` when `dirs_only`), in libuv's
/// sorted order; `None` where it throws.
pub(super) fn names(dir: &str, dirs_only: bool) -> Result<Option<Vec<String>>, Unreproduced> {
    super::stopped()?;
    let Ok(read) = std::fs::read_dir(dir) else {
        return Ok(None);
    };
    let mut names = Vec::new();
    for entry in read.flatten() {
        if dirs_only && !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or(Unreproduced("a file name that is not UTF-8"))?
            .to_owned();
        names.push(name);
    }
    names.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    Ok(Some(names))
}

fn mtime(path: &str) -> Option<f64> {
    std::fs::metadata(path)
        .ok()
        .map(|meta| node_path::mtime_ms(&meta))
}

/// `JSON.parse(text)`; a lone surrogate escape anywhere in it goes to the original.
pub(super) fn parse_json(text: &str) -> Result<Option<Value>, Unreproduced> {
    let Some(value) = parse_line(text)? else {
        return Ok(None);
    };
    lone_surrogate_in(text, &[Some(&value)])?;
    Ok(Some(value))
}

/// `JSON.parse(await readFile(path, "utf-8"))`, `None` where either throws.
pub(super) fn read_json_file(path: &str) -> Result<Option<Value>, Unreproduced> {
    super::stopped()?;
    let Ok(meta) = std::fs::metadata(path) else {
        return Ok(None);
    };
    if meta.is_file() && meta.len() > MAX_JSON_FILE_BYTES {
        return Err(Unreproduced("a JSON file past 32 MiB"));
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(None);
    };
    parse_json(&String::from_utf8_lossy(&bytes))
}

/// `a ?? b ?? c`.
pub(super) fn first_defined<'a>(values: &[Option<&'a Value>]) -> Option<&'a Value> {
    values.iter().flatten().find(|v| !v.is_null()).copied()
}

/// `a || b || fallback` where only strings are expected; a truthy value of another type goes to
/// the original.
pub(super) fn string_or(values: &[Option<&Value>], fallback: &str) -> Result<String, Unreproduced> {
    for value in values {
        if truthy(*value) {
            return match value {
                Some(Value::String(s)) => Ok(s.clone()),
                _ => Err(Unreproduced(
                    "a value that is not a string where one is used",
                )),
            };
        }
    }
    Ok(fallback.to_owned())
}

/// `value ?? null` where a string is expected.
pub(super) fn string_or_null(value: Option<&Value>) -> Result<Option<String>, Unreproduced> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(Unreproduced(
            "a value that is not a string where one is used",
        )),
    }
}

/// An object's values in JavaScript's property order.
fn js_values(map: &Map<String, Value>) -> Vec<&Value> {
    let (mut indexes, others): (Vec<_>, Vec<_>) =
        map.iter().partition(|(k, _)| js::is_array_index(k));
    indexes.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or_default());
    indexes.into_iter().chain(others).map(|(_, v)| v).collect()
}

fn entry(agent: &'static str, model: String, timestamp_ms: f64, session_id: &str) -> Entry {
    Entry {
        agent,
        model,
        timestamp_ms,
        cwd: None,
        session_id: session_id.to_owned(),
        uncached_input: 0.0,
        cached_input: 0.0,
        cache_write_5m: 0.0,
        cache_write_1h: 0.0,
        output: 0.0,
        reasoning_output: 0.0,
        cost_usd: None,
    }
}

/// `...(cost > 0 ? { costUsd: cost } : {})`.
fn cost(value: f64) -> Option<f64> {
    (value > 0.0).then_some(value)
}

// ---------------------------------------------------------------------------------------------
// agy.ts
// ---------------------------------------------------------------------------------------------

/// `findUsage`.
fn find_usage(value: &Value, depth: u32) -> Option<&Map<String, Value>> {
    if depth > 5 {
        return None;
    }
    let current = value.as_object()?;
    for key in ["usage", "usage_metadata", "usageMetadata"] {
        if let Some(usage) = current.get(key).and_then(Value::as_object) {
            return Some(usage);
        }
    }
    js_values(current)
        .into_iter()
        .find_map(|child| find_usage(child, depth + 1))
}

/// `numberAt`: the first key holding a finite number, at least 0.
fn number_at(usage: &Map<String, Value>, keys: &[&str]) -> f64 {
    keys.iter()
        .find_map(|k| {
            usage
                .get(*k)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
        })
        .map_or(0.0, |n| n.max(0.0))
}

/// `parseAgyTranscriptLine` on a parsed line.
fn agy_entry(
    value: &Value,
    session_id: &str,
    cwd: Option<String>,
) -> Result<Option<Entry>, Unreproduced> {
    let Some(usage) = find_usage(value, 0) else {
        return Ok(None);
    };
    let input = number_at(
        usage,
        &[
            "input_tokens",
            "inputTokens",
            "prompt_token_count",
            "promptTokenCount",
        ],
    );
    let cached = number_at(
        usage,
        &[
            "cached_input_tokens",
            "cachedInputTokens",
            "cached_content_token_count",
            "cachedContentTokenCount",
        ],
    );
    let output = number_at(
        usage,
        &[
            "output_tokens",
            "outputTokens",
            "candidates_token_count",
            "candidatesTokenCount",
        ],
    );
    let reasoning = number_at(
        usage,
        &[
            "reasoning_tokens",
            "reasoningTokens",
            "thoughts_token_count",
            "thoughtsTokenCount",
        ],
    );
    if input + cached + output == 0.0 {
        return Ok(None);
    }
    let value = Some(value);
    let raw = first_defined(&[
        get(value, "created_at"),
        get(value, "timestamp"),
        get(value, "createdAt"),
        usage.get("timestamp"),
    ]);
    let timestamp_ms = match raw {
        Some(Value::Number(n)) => {
            let n = n.as_f64().unwrap_or(f64::NAN);
            if n < 1e12 { n * 1000.0 } else { n }
        }
        Some(Value::String(s)) if s.is_empty() => f64::NAN,
        Some(Value::String(s)) => {
            js::parse_iso(s).ok_or(Unreproduced("a timestamp that is not ISO"))? as f64
        }
        _ => f64::NAN,
    };
    if !timestamp_ms.is_finite() {
        return Ok(None);
    }
    let model = match first_defined(&[
        get(value, "model"),
        usage.get("model"),
        get(value, "model_id"),
    ]) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(m)) => match m.get("id") {
            None | Some(Value::Null) => "antigravity".into(),
            Some(Value::String(id)) => id.clone(),
            Some(_) => return Err(Unreproduced("a model id that is not a string")),
        },
        _ => "antigravity".into(),
    };
    Ok(Some(Entry {
        cwd,
        uncached_input: (input - cached).max(0.0),
        cached_input: input.min(cached),
        output,
        reasoning_output: output.min(reasoning),
        ..entry("agy", model, timestamp_ms, session_id)
    }))
}

/// `collectAgyEntries`.
fn agy(
    home: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let brain = join(&[home, ".gemini", "antigravity-cli", "brain"]);
    let mut out = Contribution::default();
    let Some(sessions) = names(&brain, false)? else {
        return Ok(out);
    };
    for session_id in sessions {
        let path = join(&[
            &brain,
            &session_id,
            ".system_generated",
            "logs",
            "transcript_full.jsonl",
        ]);
        match mtime(&path) {
            Some(m) if m >= cutoff => {}
            _ => continue,
        }
        out.scanned += 1;
        let mut cwd: Option<String> = None;
        for_each_line(&path, |line| {
            let Some(value) = parse_json(line)? else {
                return Ok(Flow::Next);
            };
            let envelope = Some(&value).filter(|v| v.is_object());
            if cwd.as_deref().is_none_or(str::is_empty) {
                let workspace = get(envelope, "workspace").filter(|w| w.is_object());
                let candidate = first_defined(&[
                    get(envelope, "cwd"),
                    get(workspace, "current_dir"),
                    get(workspace, "project_dir"),
                ]);
                if let Some(Value::String(c)) = candidate {
                    cwd = Some(c.clone());
                }
            }
            if !labels.contains_key(&session_id)
                && get(envelope, "type").and_then(Value::as_str) == Some("USER_INPUT")
                && let Some(label) = to_session_label(get(envelope, "content"))?
            {
                labels.insert(session_id.clone(), Value::String(label));
            }
            if let Some(e) = agy_entry(&value, &session_id, cwd.clone())?
                && e.timestamp_ms >= cutoff
            {
                out.entries.push(e);
            }
            Ok(Flow::Next)
        })?;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// grok.ts
// ---------------------------------------------------------------------------------------------

/// `grokHomes`: `~/.grok`, then `GROK_HOME`.
fn grok_homes(home: &str, from_env: Option<&str>) -> Result<Vec<String>, Unreproduced> {
    let mut homes = vec![join(&[home, ".grok"])];
    if let Some(dir) = from_env {
        let dir = absolute(dir.to_owned())?;
        if !homes.contains(&dir) {
            homes.push(dir);
        }
    }
    Ok(homes)
}

struct GrokMeta {
    model: Option<String>,
    cwd: Option<String>,
    label: Option<String>,
}

/// `indexGrokSessions`: `summary.json` of each wanted sid, at most 4096 session folders visited.
fn index_grok_sessions(
    home: &str,
    wanted: &std::collections::HashSet<String>,
) -> Result<std::collections::HashMap<String, GrokMeta>, Unreproduced> {
    let mut meta = std::collections::HashMap::new();
    let sessions_dir = join(&[home, "sessions"]);
    let Some(groups) = names(&sessions_dir, true)? else {
        return Ok(meta);
    };
    let mut visited = 0;
    for group in groups {
        let Some(sids) = names(&join(&[&sessions_dir, &group]), true)? else {
            continue;
        };
        for sid in sids {
            visited += 1;
            if visited > MAX_GROK_SESSION_DIRS {
                return Ok(meta);
            }
            if !wanted.contains(&sid) || meta.contains_key(&sid) {
                continue;
            }
            let Some(summary) =
                read_json_file(&join(&[&sessions_dir, &group, &sid, "summary.json"]))?
            else {
                continue;
            };
            // `summary.info?.cwd` on `null` throws, and the catch skips the session.
            if summary.is_null() {
                continue;
            }
            let summary = Some(&summary);
            meta.insert(
                sid,
                GrokMeta {
                    model: get(summary, "current_model_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    cwd: get(get(summary, "info"), "cwd")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    label: Some(string_or(
                        &[
                            get(summary, "session_summary"),
                            get(summary, "generated_title"),
                        ],
                        "",
                    )?)
                    .filter(|l| !l.is_empty()),
                },
            );
        }
    }
    Ok(meta)
}

/// `collectGrokEntries` for one home.
fn grok(
    home: &str,
    cutoff: f64,
    now: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let log = join(&[home, "logs", "unified.jsonl"]);
    let Some(mtime_ms) = mtime(&log) else {
        return Ok(Contribution::default());
    };
    let mut pending: Vec<Entry> = Vec::new();
    for_each_line(&log, |line| {
        if !line.contains(r#""shell.turn.inference_done""#) {
            return Ok(Flow::Next);
        }
        let Some(parsed) = parse_json(line)? else {
            return Ok(Flow::Next);
        };
        let parsed = Some(&parsed);
        if get(parsed, "msg").and_then(Value::as_str) != Some("shell.turn.inference_done") {
            return Ok(Flow::Next);
        }
        let ctx = get(parsed, "ctx");
        let sid = get(parsed, "sid")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !truthy(ctx) || sid.is_empty() {
            return Ok(Flow::Next);
        }
        let timestamp_ms = entry_timestamp(get(parsed, "ts"), mtime_ms, now)?;
        if timestamp_ms < cutoff {
            return Ok(Flow::Next);
        }
        let prompt = num(get(ctx, "prompt_tokens"));
        let cached = num(get(ctx, "cached_prompt_tokens"));
        pending.push(Entry {
            uncached_input: (prompt - cached).max(0.0),
            cached_input: cached,
            output: num(get(ctx, "completion_tokens")),
            reasoning_output: num(get(ctx, "reasoning_tokens")),
            ..entry("grok", "unknown".into(), timestamp_ms, sid)
        });
        Ok(Flow::Next)
    })?;
    let mut out = Contribution {
        entries: Vec::new(),
        scanned: 1,
    };
    if pending.is_empty() {
        return Ok(out);
    }
    let wanted = pending.iter().map(|e| e.session_id.clone()).collect();
    let sessions = index_grok_sessions(home, &wanted)?;
    for mut e in pending {
        if let Some(meta) = sessions.get(&e.session_id) {
            if let Some(model) = meta.model.as_deref().filter(|m| !m.is_empty()) {
                e.model = model.to_owned();
            }
            e.cwd = meta.cwd.clone();
            if let Some(label) = &meta.label {
                labels.insert(e.session_id.clone(), Value::String(label.clone()));
            }
        }
        out.entries.push(e);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// opencode.ts and opencode-rows.ts
// ---------------------------------------------------------------------------------------------

/// `opencodeMessageToEntry`.
pub(super) fn opencode_message_to_entry(
    message: &Value,
    session_id: &str,
    cutoff: f64,
) -> Result<Option<Entry>, Unreproduced> {
    let message = Some(message);
    if get(message, "role").and_then(Value::as_str) != Some("assistant") {
        return Ok(None);
    }
    let time = get(message, "time");
    let timestamp_ms = num(first_defined(&[
        get(time, "completed"),
        get(time, "created"),
    ]));
    if timestamp_ms == 0.0 || timestamp_ms < cutoff {
        return Ok(None);
    }
    let tokens = get(message, "tokens");
    if !truthy(tokens) {
        return Ok(None);
    }
    let uncached_input = num(get(tokens, "input"));
    let cache = get(tokens, "cache");
    let cached_input = num(get(cache, "read"));
    let cache_write = num(get(cache, "write"));
    let output = num(get(tokens, "output"));
    if uncached_input + cached_input + cache_write + output == 0.0 {
        return Ok(None);
    }
    let model = string_or(&[get(message, "modelID")], "unknown")?;
    Ok(Some(Entry {
        cwd: get(get(message, "path"), "cwd")
            .and_then(Value::as_str)
            .map(str::to_owned),
        uncached_input,
        cached_input,
        cache_write_5m: cache_write,
        output,
        reasoning_output: num(get(tokens, "reasoning")),
        cost_usd: cost(num(get(message, "cost"))),
        ..entry("opencode", model, timestamp_ms, session_id)
    }))
}

/// `collectOpencodeEntries`: the database when `opencode.db` is a file, else the JSON tree.
fn opencode(
    data_dir: &str,
    cutoff: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let db = join(&[data_dir, "opencode.db"]);
    if std::fs::metadata(&db).is_ok_and(|m| m.is_file()) {
        return super::stores::opencode(&db, cutoff, labels);
    }
    let storage = join(&[data_dir, "storage"]);
    let message_root = join(&[&storage, "message"]);
    let mut out = Contribution::default();
    let Some(session_dirs) = names(&message_root, true)? else {
        return Ok(out);
    };
    let mut seen = std::collections::HashSet::new();
    for session_dir in session_dirs {
        let dir = join(&[&message_root, &session_dir]);
        match mtime(&dir) {
            Some(m) if m >= cutoff => {}
            _ => continue,
        }
        let Some(files) = names(&dir, false)? else {
            continue;
        };
        for file in files.iter().filter(|f| f.ends_with(".json")) {
            out.scanned += 1;
            let Some(message) = read_json_file(&join(&[&dir, file]))? else {
                continue;
            };
            // `message.sessionID` on `null` throws outside every `try`: the collector rejects.
            if message.is_null() {
                return Ok(Contribution::default());
            }
            let session_id = string_or_null(get(Some(&message), "sessionID"))?
                .unwrap_or_else(|| session_dir.clone());
            let Some(e) = opencode_message_to_entry(&message, &session_id, cutoff)? else {
                continue;
            };
            seen.insert(session_id);
            out.entries.push(e);
        }
    }
    if !seen.is_empty() {
        opencode_titles(&storage, &seen, labels)?;
    }
    Ok(out)
}

/// `readSessionTitles`.
fn opencode_titles(
    storage: &str,
    wanted: &std::collections::HashSet<String>,
    labels: &mut Map<String, Value>,
) -> Result<(), Unreproduced> {
    let root = join(&[storage, "session"]);
    let Some(project_dirs) = names(&root, true)? else {
        return Ok(());
    };
    for project_dir in project_dirs {
        let Some(files) = names(&join(&[&root, &project_dir]), false)? else {
            continue;
        };
        for file in files {
            let Some(session_id) = file.strip_suffix(".json") else {
                continue;
            };
            if !wanted.contains(session_id) || labels.contains_key(session_id) {
                continue;
            }
            let Some(session) = read_json_file(&join(&[&root, &project_dir, &file]))? else {
                continue;
            };
            if let Some(title) = get(Some(&session), "title")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                labels.insert(session_id.to_owned(), Value::String(title.to_owned()));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// pi.ts
// ---------------------------------------------------------------------------------------------

/// `collectPiEntries(agent, days, ...)`.
fn pi(
    agent: &'static str,
    root: &str,
    days: f64,
    cutoff: f64,
    now: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let files = collect_log_files(root, days + 1.0, now)?;
    let mut out = Contribution {
        entries: Vec::new(),
        scanned: files.len(),
    };
    for file in &files {
        let session_id = session_id_for_file(&file.path);
        let mut session_cwd: Option<String> = None;
        for_each_line(&file.path, |line| {
            let want_label = !labels.contains_key(&session_id);
            if !line.contains(r#""session""#)
                && !line.contains(r#""assistant""#)
                && !(want_label && line.contains(r#""user""#))
            {
                return Ok(Flow::Next);
            }
            let Some(parsed) = parse_json(line)? else {
                return Ok(Flow::Next);
            };
            let parsed = Some(&parsed);
            let kind = get(parsed, "type").and_then(Value::as_str);
            if kind == Some("session") {
                if let Some(c) = get(parsed, "cwd").and_then(Value::as_str) {
                    session_cwd = Some(c.to_owned());
                }
                return Ok(Flow::Next);
            }
            if kind != Some("message") {
                return Ok(Flow::Next);
            }
            let message = get(parsed, "message");
            if !truthy(message) {
                return Ok(Flow::Next);
            }
            let role = get(message, "role").and_then(Value::as_str);
            if want_label && role == Some("user") {
                let Ok(text) = content_text(get(message, "content")) else {
                    return Ok(Flow::StopFile);
                };
                if let Some(label) = to_session_label(text)? {
                    labels.insert(session_id.clone(), Value::String(label));
                }
                return Ok(Flow::Next);
            }
            if role != Some("assistant") {
                return Ok(Flow::Next);
            }
            let usage = get(message, "usage");
            if !truthy(usage) || !truthy(get(message, "model")) {
                return Ok(Flow::Next);
            }
            let model = string_or(&[get(message, "model")], "")?;
            let timestamp_ms = match get(message, "timestamp").and_then(Value::as_f64) {
                Some(t) if t > 0.0 => t,
                _ => entry_timestamp(get(parsed, "timestamp"), file.mtime_ms, now)?,
            };
            if timestamp_ms < cutoff {
                return Ok(Flow::Next);
            }
            out.entries.push(Entry {
                cwd: session_cwd.clone(),
                uncached_input: num(get(usage, "input")),
                cached_input: num(get(usage, "cacheRead")),
                cache_write_5m: num(get(usage, "cacheWrite")),
                output: num(get(usage, "output")),
                cost_usd: cost(num(get(get(usage, "cost"), "total"))),
                ..entry(agent, model, timestamp_ms, &session_id)
            });
            Ok(Flow::Next)
        })?;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// fx.ts
// ---------------------------------------------------------------------------------------------

/// `collectFxEntries`: checkpoints hold cumulative per-model totals, diffed per model.
fn fx(root: &str, cutoff: f64) -> Result<Contribution, Unreproduced> {
    let mut out = Contribution::default();
    let Some(session_dirs) = names(root, true)? else {
        return Ok(out);
    };
    for session_dir in session_dirs {
        let events = join(&[root, &session_dir, "events.jsonl"]);
        match mtime(&events) {
            Some(m) if m >= cutoff => {}
            _ => continue,
        }
        out.scanned += 1;
        let mut cwd = Value::Null;
        let mut previous: std::collections::HashMap<String, [f64; 5]> =
            std::collections::HashMap::new();
        for_each_line(&events, |line| {
            if !line.contains(r#""session_started""#) && !line.contains(r#""usage_checkpointed""#) {
                return Ok(Flow::Next);
            }
            let Some(parsed) = parse_json(line)? else {
                return Ok(Flow::Next);
            };
            let parsed = Some(&parsed);
            let payload = get(parsed, "payload");
            let kind = get(parsed, "kind").and_then(Value::as_str);
            if kind == Some("session_started") {
                if let Some(root) = first_defined(&[
                    get(payload, "workspace_root"),
                    get(payload, "origin_workspace_root"),
                ]) {
                    cwd = root.clone();
                }
                return Ok(Flow::Next);
            }
            if kind != Some("usage_checkpointed") {
                return Ok(Flow::Next);
            }
            let timestamp_ms = num(get(parsed, "timestamp_ms"));
            let models = match get(get(payload, "usage"), "models") {
                None | Some(Value::Null) | Some(Value::String(_)) => return Ok(Flow::Next),
                Some(Value::Array(models)) => models,
                // `for…of` over a value that is not iterable throws.
                Some(_) => return Ok(Flow::StopFile),
            };
            for model in models {
                if model.is_null() {
                    return Ok(Flow::StopFile);
                }
                let model = Some(model);
                if !truthy(get(model, "model")) {
                    continue;
                }
                let name = string_or(&[get(model, "model")], "")?;
                let current = [
                    "total_cost",
                    "input_tokens",
                    "output_tokens",
                    "cache_read_tokens",
                    "cache_write_tokens",
                ]
                .map(|k| num(get(model, k)));
                let before = previous.insert(name.clone(), current).unwrap_or([0.0; 5]);
                let d = |i: usize| (current[i] - before[i]).max(0.0);
                let (spent, input, output, cached, cache_write) = (d(0), d(1), d(2), d(3), d(4));
                if input + cached + cache_write + output == 0.0 {
                    continue;
                }
                if timestamp_ms == 0.0 || timestamp_ms < cutoff {
                    continue;
                }
                let cwd = string_or_null(Some(&cwd))?;
                out.entries.push(Entry {
                    cwd,
                    uncached_input: (input - cached).max(0.0),
                    cached_input: cached,
                    cache_write_5m: cache_write,
                    output,
                    cost_usd: cost(spent),
                    ..entry("fx", name, timestamp_ms, &session_dir)
                });
            }
            Ok(Flow::Next)
        })?;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// muse.ts
// ---------------------------------------------------------------------------------------------

struct MuseLine {
    session_id: Option<String>,
    timestamp_ms: f64,
    record_id: Option<String>,
    workspace_root: Option<String>,
    model_id: Option<String>,
    prompt: Option<String>,
    usage: Option<Value>,
    completed_model: Option<String>,
}

/// `parseMuseLine`.
fn parse_muse_line(line: &str) -> Result<Option<MuseLine>, Unreproduced> {
    let Some(envelope) = parse_json(line)? else {
        return Ok(None);
    };
    let envelope = Some(&envelope);
    let payload = get(envelope, "payload");
    if !truthy(payload) || !payload.is_some_and(|p| p.is_object() || p.is_array()) {
        return Ok(None);
    }
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    let event = if get(payload, "kind").and_then(Value::as_str) == Some("run") {
        get(payload, "event")
    } else {
        None
    };
    let event_kind = get(event, "kind").and_then(Value::as_str);
    let stream = get(envelope, "stream");
    let metadata =
        get(envelope, "payload_type").and_then(Value::as_str) == Some("runtime.session.metadata");
    let record = get(payload, "record");
    let usage = get(event, "usage").filter(|u| truthy(Some(u)) && (u.is_object() || u.is_array()));
    Ok(Some(MuseLine {
        session_id: if get(stream, "kind").and_then(Value::as_str) == Some("session") {
            text(get(stream, "id"))
        } else {
            None
        },
        timestamp_ms: match get(envelope, "recorded_at").and_then(Value::as_f64) {
            Some(raw) if raw.is_finite() && raw > 0.0 => {
                if raw > 1e14 {
                    (raw / 1000.0).floor()
                } else {
                    raw
                }
            }
            _ => 0.0,
        },
        record_id: text(get(payload, "source_run_record_id")).or_else(|| text(get(envelope, "id"))),
        workspace_root: if metadata {
            text(get(record, "workspace_root"))
        } else {
            None
        },
        model_id: if metadata {
            text(get(record, "model_id"))
        } else {
            None
        },
        prompt: if event_kind == Some("started") {
            text(get(event, "prompt"))
        } else {
            None
        },
        usage: if event_kind == Some("model_completed") {
            usage.cloned()
        } else {
            None
        },
        completed_model: if event_kind == Some("model_completed") {
            text(get(event, "model"))
        } else {
            None
        },
    }))
}

/// `collectMuseEntries`: `session.jsonl` logs outside dot-folders, record ids deduped across them.
fn muse(
    root: &str,
    days: f64,
    cutoff: f64,
    now: f64,
    labels: &mut Map<String, Value>,
) -> Result<Contribution, Unreproduced> {
    let prefix = format!("{}/", node_path::normalize(root).trim_end_matches('/'));
    let files: Vec<_> = collect_log_files(root, days + 1.0, now)?
        .into_iter()
        .filter(|f| {
            js::basename(&f.path) == "session.jsonl"
                && !f
                    .path
                    .strip_prefix(&prefix)
                    .unwrap_or(&f.path)
                    .split('/')
                    .any(|segment| segment.starts_with('.'))
        })
        .collect();
    let mut out = Contribution {
        entries: Vec::new(),
        scanned: files.len(),
    };
    let mut seen_records = std::collections::HashSet::new();
    for file in &files {
        let mut session_id = js::basename(node_path::dirname(&file.path).as_str());
        let mut cwd: Option<String> = None;
        let mut model: Option<String> = None;
        let mut label: Option<String> = None;
        let mut pending: Vec<Entry> = Vec::new();
        for_each_line(&file.path, |line| {
            if !line.contains(r#""model_completed""#)
                && !line.contains(r#""runtime.session.metadata""#)
                && !line.contains(r#""kind":"started""#)
            {
                return Ok(Flow::Next);
            }
            let Some(parsed) = parse_muse_line(line)? else {
                return Ok(Flow::Next);
            };
            let nonempty = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
            if let Some(id) = nonempty(&parsed.session_id) {
                session_id = id;
            }
            if cwd.is_none()
                && let Some(root) = nonempty(&parsed.workspace_root)
            {
                cwd = Some(root);
            }
            if model.is_none()
                && let Some(m) = nonempty(&parsed.model_id)
            {
                model = Some(m);
            }
            if label.is_none()
                && let Some(prompt) = nonempty(&parsed.prompt)
            {
                label = to_session_label(Some(&Value::String(prompt)))?;
            }
            let Some(usage) = parsed.usage.as_ref() else {
                return Ok(Flow::Next);
            };
            let usage = Some(usage);
            let timestamp_ms = if parsed.timestamp_ms != 0.0 {
                parsed.timestamp_ms
            } else {
                file.mtime_ms
            };
            if timestamp_ms < cutoff {
                return Ok(Flow::Next);
            }
            if let Some(id) = nonempty(&parsed.record_id) {
                if seen_records.contains(&id) {
                    return Ok(Flow::Next);
                }
                seen_records.insert(id);
            }
            let input = num(first_defined(&[
                get(usage, "input_tokens"),
                get(usage, "prompt_tokens"),
            ]));
            let cached = num(get(usage, "cached_tokens"));
            let cached_input = if cached == 0.0 {
                num(get(usage, "cache_read_tokens"))
            } else {
                cached
            };
            let uncached_input = (input - cached_input).max(0.0);
            let cache_write = num(get(usage, "cache_write_tokens"));
            let output = num(get(usage, "output_tokens"));
            if uncached_input + cached_input + cache_write + output == 0.0 {
                return Ok(Flow::Next);
            }
            let micros = num(get(usage, "cost_micros"));
            let name = parsed
                .completed_model
                .clone()
                .or_else(|| model.clone())
                .unwrap_or_else(|| "unknown".into());
            pending.push(Entry {
                cwd: cwd.clone(),
                uncached_input,
                cached_input,
                cache_write_5m: cache_write,
                output,
                reasoning_output: num(get(usage, "reasoning_tokens")),
                cost_usd: (micros > 0.0).then(|| micros / 1e6),
                ..entry("muse", name, timestamp_ms, "")
            });
            Ok(Flow::Next)
        })?;
        for mut e in pending {
            e.session_id = session_id.clone();
            if e.cwd.is_none() {
                e.cwd = cwd.clone();
            }
            if e.model == "unknown"
                && let Some(m) = &model
            {
                e.model = m.clone();
            }
            out.entries.push(e);
        }
        if let Some(label) = label.filter(|l| !l.is_empty())
            && !labels.contains_key(&session_id)
        {
            labels.insert(session_id.clone(), Value::String(label));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// hermes-homes.ts
// ---------------------------------------------------------------------------------------------

/// `hermesHomes`: `~/.hermes`, its `profiles/*`, then `HERMES_HOME` (a leading `~` read as the
/// home), each by real path, without repeats.
fn hermes_homes(home: &str, from_env: Option<&str>) -> Result<Vec<String>, Unreproduced> {
    let root = join(&[home, ".hermes"]);
    let mut candidates = vec![root.clone()];
    if let Some(profiles) = names(&join(&[&root, "profiles"]), true)? {
        candidates.extend(profiles.iter().map(|p| join(&[&root, "profiles", p])));
    }
    if let Some(dir) = from_env {
        let expanded = match dir.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') => {
                format!("{home}{rest}")
            }
            _ => dir.to_owned(),
        };
        candidates.push(absolute(expanded)?);
    }
    let mut homes: Vec<String> = Vec::new();
    for candidate in candidates {
        let Ok(real) = std::fs::canonicalize(&candidate) else {
            continue;
        };
        let real = real
            .to_str()
            .ok_or(Unreproduced("a Hermes home that is not UTF-8"))?
            .to_owned();
        if !homes.contains(&real) {
            homes.push(real);
        }
    }
    Ok(homes)
}
