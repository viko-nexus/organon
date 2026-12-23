//! The Claude and Codex half of `collectUsageEntries` (trpc/router/usage/history/entries.ts),
//! phase 13 step 6-3d-1: the transcript walk of `logs.ts` and the line parsers of `parse.ts`.
//!
//! `usage.history` and `usage.leaderboardPayload` read these entries plus eleven more agents'
//! stores (Cursor's over its API), then price and bucket them (6-3d-2 to 6-3d-5).
//!
//! Memory: a transcript is read in 64 KiB chunks and one line is held at a time, at most
//! `MAX_LINE_LENGTH` bytes. The original skips a line past 32 Mi UTF-16 units; here a line past
//! 32 MiB is skipped only when it is ASCII (bytes are units then), and any other case where the
//! two counts could disagree goes to the original.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};

use serde_json::{Map, Value};

use super::{Env, claude_profiles, codex_homes, join, truthy};
use crate::{js, node_path};

const DAY_MS: f64 = 86_400_000.0;
/// `MAX_LINE_LENGTH` (parse.ts).
pub(super) const MAX_LINE_LENGTH: usize = 32 * 1024 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;
const SESSION_LABEL_MAX: usize = 80;
/// `entryTimestamp`'s clock-skew tolerance.
const FUTURE_SKEW_MS: f64 = 26.0 * 60.0 * 60.0 * 1000.0;

/// An input the original reads in a way this port does not rebuild: the original answers.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unreproduced(pub &'static str);

impl From<super::Unparsed> for Unreproduced {
    fn from(_: super::Unparsed) -> Self {
        Self("a profile file serde_json refuses")
    }
}

/// `LogFile` (logs.ts).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LogFile {
    pub path: String,
    pub mtime_ms: f64,
}

/// `UsageLogEntry` (parse.ts), for the two agents read here.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub agent: &'static str,
    pub model: String,
    pub timestamp_ms: f64,
    pub cwd: Option<String>,
    pub session_id: String,
    pub uncached_input: f64,
    pub cached_input: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub output: f64,
    pub reasoning_output: f64,
    /// A cost the agent itself reported, in USD; it replaces the list-rate estimate.
    pub cost_usd: Option<f64>,
}

/// `CollectedUsage` (entries.ts). The maps keep the original's `Map` insertion order.
#[derive(Debug, Default)]
pub(super) struct Collected {
    pub entries: Vec<Entry>,
    pub session_labels: Map<String, Value>,
    pub prompt_counts: Map<String, Value>,
    pub scanned_files: usize,
}

/// What the walk takes from the host: `HOME` (already checked by `super::home`),
/// `CLAUDE_CONFIG_DIR` and the Codex home variables.
pub(super) struct Sources<'a> {
    pub home: &'a str,
    pub claude_config_dir: Option<&'a str>,
    pub env: &'a Env,
    /// Cursor's usage events from [`cursor::fetch_events`], fetched while the walk runs and
    /// waited for when Cursor's turn comes; called once. `None` adds no Cursor entries, as the
    /// original's signed-out or failed read does.
    pub cursor_events: &'a dyn Fn() -> Result<Option<Vec<Value>>, Unreproduced>,
}

// ---------------------------------------------------------------------------------------------
// entries.ts
// ---------------------------------------------------------------------------------------------

/// The Claude and Codex part of `collectUsageEntries(days, cutoffMs)`; `now_ms` is `Date.now()`.
pub(super) fn collect(
    sources: &Sources<'_>,
    days: f64,
    cutoff_ms: f64,
    now_ms: f64,
    cwd_candidates: &[String],
) -> Result<Collected, Unreproduced> {
    let home = sources.home;
    let mut claude_homes = vec![join(&[home, ".claude"]), join(&[home, ".config", "claude"])];
    // A `Set`: first position kept.
    let add = |homes: &mut Vec<String>, dir: String| {
        if !homes.contains(&dir) {
            homes.push(dir);
        }
    };
    for dir in sources.claude_config_dir.unwrap_or_default().split(',') {
        let dir = js::trim(dir);
        if !dir.is_empty() {
            add(&mut claude_homes, dir.to_owned());
        }
    }
    for profile in claude_profiles(home, false)? {
        add(&mut claude_homes, profile.config_dir);
    }
    let codex =
        codex_homes(home, sources.env).ok_or(Unreproduced("the Codex home does not resolve"))?;

    let claude_roots = real_roots(claude_homes.iter().map(|h| join(&[h, "projects"])))?;
    let codex_roots = real_roots(codex.iter().map(|(h, _)| join(&[h, "sessions"])))?;
    let files = |roots: &[String]| -> Result<Vec<LogFile>, Unreproduced> {
        let mut all = Vec::new();
        for root in roots {
            all.extend(collect_log_files(root, days + 1.0, now_ms)?);
        }
        Ok(dedupe_log_files(all))
    };
    let claude_files = files(&claude_roots)?;
    let codex_files = files(&codex_roots)?;

    let mut out = Collected::default();
    let mut by_message = Messages::default();
    let mut seen_prompts = HashSet::new();
    for file in &claude_files {
        parse_claude_log_file(
            file,
            &mut by_message,
            cutoff_ms,
            now_ms,
            &mut out,
            &mut seen_prompts,
        )?;
    }
    out.entries.append(&mut by_message.entries);
    for file in &codex_files {
        parse_codex_log_file(file, cutoff_ms, now_ms, &mut out)?;
    }
    let extra = collectors::collect(
        sources,
        days,
        cutoff_ms,
        now_ms,
        cwd_candidates,
        &mut out.session_labels,
    )?;
    out.scanned_files = claude_files.len() + codex_files.len() + extra.scanned;
    out.entries.extend(extra.entries);
    Ok(out)
}

/// `resolveRoots`: each root's `realpath`, absent ones dropped, duplicates dropped.
fn real_roots(roots: impl Iterator<Item = String>) -> Result<Vec<String>, Unreproduced> {
    let mut resolved: Vec<String> = Vec::new();
    for root in roots {
        // A relative root resolves against the original's own working directory.
        if !node_path::is_absolute(&root) {
            return Err(Unreproduced("a relative transcript root"));
        }
        let Ok(real) = std::fs::canonicalize(&root) else {
            continue;
        };
        let real = real
            .to_str()
            .ok_or(Unreproduced("a transcript root that is not UTF-8"))?
            .to_owned();
        if !resolved.contains(&real) {
            resolved.push(real);
        }
    }
    Ok(resolved)
}

// ---------------------------------------------------------------------------------------------
// logs.ts
// ---------------------------------------------------------------------------------------------

/// `collectLogFiles`: `.jsonl` files under `root` changed within `max_age_days`, in the order
/// libuv's sorted `scandir` walks them. Directory symlinks are not followed.
pub(super) fn collect_log_files(
    root: &str,
    max_age_days: f64,
    now_ms: f64,
) -> Result<Vec<LogFile>, Unreproduced> {
    fn walk(dir: &str, cutoff: f64, out: &mut Vec<LogFile>) -> Result<(), Unreproduced> {
        stopped()?;
        let Ok(read) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by(|a, b| a.file_name().as_bytes().cmp(b.file_name().as_bytes()));
        for entry in entries {
            let name = entry.file_name();
            let name = name
                .to_str()
                .ok_or(Unreproduced("a transcript name that is not UTF-8"))?;
            let path = join(&[dir, name]);
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(&path, cutoff, out)?;
            } else if kind.is_file()
                && name.ends_with(".jsonl")
                && let Ok(meta) = std::fs::metadata(&path)
            {
                let mtime_ms = node_path::mtime_ms(&meta);
                if mtime_ms >= cutoff {
                    out.push(LogFile { path, mtime_ms });
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, now_ms - max_age_days * DAY_MS, &mut out)?;
    Ok(out)
}

/// `dedupeLogFiles`: one entry per path, at its first position, with its last value.
fn dedupe_log_files(files: Vec<LogFile>) -> Vec<LogFile> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<LogFile> = Vec::new();
    for file in files {
        match at.get(&file.path) {
            Some(&i) => out[i] = file,
            None => {
                at.insert(file.path.clone(), out.len());
                out.push(file);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// parse.ts
// ---------------------------------------------------------------------------------------------

/// What a line callback tells `for_each_line`: go on, or stop the file, where the original's
/// callback throws a `TypeError` and its `try` swallows the rest of the file.
#[derive(Debug, PartialEq, Eq)]
enum Flow {
    Next,
    StopFile,
}

/// `forEachLine`: every `\n`-ended line of a UTF-8 file, a trailing `\r` stripped, bad bytes
/// read as U+FFFD. An unreadable file, or one that fails mid-read, yields what was read.
fn for_each_line(
    path: &str,
    mut on_line: impl FnMut(&str) -> Result<Flow, Unreproduced>,
) -> Result<(), Unreproduced> {
    stopped()?;
    let Ok(mut file) = std::fs::File::open(path) else {
        return Ok(());
    };
    let mut chunk = vec![0u8; CHUNK_BYTES];
    let mut line: Vec<u8> = Vec::new();
    // The current line passed MAX_LINE_LENGTH bytes: no longer held, only measured.
    let mut over: Option<(usize, bool)> = None;

    let mut finish = |line: &mut Vec<u8>, over: &mut Option<(usize, bool)>| {
        let result = match over.take() {
            // ASCII past the bound plus a `\r`: past it in UTF-16 units too, so skipped there.
            Some((bytes, true)) if bytes > MAX_LINE_LENGTH + 1 => Ok(Flow::Next),
            Some(_) => Err(Unreproduced("a transcript line near or past 32 MiB")),
            None => {
                let raw = line.strip_suffix(b"\r").unwrap_or(line);
                on_line(&String::from_utf8_lossy(raw))
            }
        };
        line.clear();
        result
    };

    loop {
        let n = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Ok(()),
        };
        let mut rest = &chunk[..n];
        loop {
            let (part, done) = match rest.iter().position(|&b| b == b'\n') {
                Some(i) => (&rest[..i], true),
                None => (rest, false),
            };
            if let Some((bytes, ascii)) = &mut over {
                *bytes += part.len();
                *ascii &= part.is_ascii();
            } else if line.len() + part.len() > MAX_LINE_LENGTH {
                over = Some((line.len() + part.len(), line.is_ascii() && part.is_ascii()));
                line = Vec::new();
            } else {
                line.extend_from_slice(part);
            }
            if !done {
                break;
            }
            if finish(&mut line, &mut over)? == Flow::StopFile {
                return Ok(());
            }
            rest = &rest[part.len() + 1..];
        }
    }
    if !line.is_empty() || over.is_some() {
        finish(&mut line, &mut over)?;
    }
    Ok(())
}

/// `JSON.parse(line)`, or `None` where it throws. serde_json refuses some text `JSON.parse`
/// takes: a lone surrogate escape (read again here with each one as `\uFFFD`, see
/// [`lone_surrogate_in`]), nesting past 128 and a number past f64, which go to the original.
/// Every other refusal is a syntax error to both.
fn parse_line(line: &str) -> Result<Option<Value>, Unreproduced> {
    let mut parsed = serde_json::from_str::<Value>(line);
    if parsed.is_err()
        && let Some(patched) = without_lone_surrogates(line)
    {
        parsed = serde_json::from_str::<Value>(&patched);
    }
    match parsed {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.is_eof() => Ok(None),
        Err(e) => {
            let message = e.to_string();
            if ["recursion limit", "out of range"]
                .iter()
                .any(|m| message.contains(m))
            {
                Err(Unreproduced("a transcript line serde_json refuses"))
            } else {
                Ok(None)
            }
        }
    }
}

/// `line` with each `\uD800`-`\uDFFF` escape that is not half of a pair written as `\uFFFD`;
/// `None` when it has none.
fn without_lone_surrogates(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let unit = |i: usize| {
        let hex = bytes.get(i..i + 4)?;
        hex.iter()
            .all(u8::is_ascii_hexdigit)
            .then(|| u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok())?
    };
    let escape = |i: usize| (bytes.get(i..i + 2) == Some(&b"\\u"[..])).then(|| unit(i + 2))?;
    let (mut out, mut i, mut copied) = (String::new(), 0, 0);
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let Some(u) = escape(i) else {
            i += 2;
            continue;
        };
        let high = (0xD800..0xDC00).contains(&u);
        if high && escape(i + 6).is_some_and(|l| (0xDC00..0xE000).contains(&l)) {
            i += 12;
        } else if high || (0xDC00..0xE000).contains(&u) {
            out.push_str(&line[copied..i]);
            out.push_str("\\uFFFD");
            i += 6;
            copied = i;
        } else {
            i += 6;
        }
    }
    (copied > 0).then(|| out + &line[copied..])
}

/// `parse_line` reads a lone surrogate escape (`"\ud800"`) as U+FFFD, where `JSON.parse` keeps
/// the lone half. On a line with a `\uD...` escape, a U+FFFD in any value the parser reads (keys
/// included) may be one of those, so the original answers; elsewhere on the line it is unread.
fn lone_surrogate_in(line: &str, read: &[Option<&Value>]) -> Result<(), Unreproduced> {
    fn has(value: &Value) -> bool {
        match value {
            Value::String(s) => s.contains('\u{fffd}'),
            Value::Array(items) => items.iter().any(has),
            Value::Object(map) => map.iter().any(|(k, v)| k.contains('\u{fffd}') || has(v)),
            _ => false,
        }
    }
    let escaped = line.contains("\\ud") || line.contains("\\uD");
    if escaped && read.iter().flatten().any(|v| has(v)) {
        return Err(Unreproduced("a lone surrogate escape in a value read"));
    }
    Ok(())
}

/// `value.key` on a parsed line: only an object has the keys read here.
fn get<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    value?.as_object()?.get(key)
}

/// `num`: a finite number above zero, else 0.
fn num(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or(0.0)
}

/// `sessionIdForFile`: the basename without `.jsonl`.
fn session_id_for_file(path: &str) -> String {
    let base = js::basename(path);
    base.strip_suffix(".jsonl").unwrap_or(&base).to_owned()
}

/// `toSessionLabel`: the first line of a real prompt, at most 80 UTF-16 units.
fn to_session_label(text: Option<&Value>) -> Result<Option<String>, Unreproduced> {
    let Some(Value::String(text)) = text else {
        return Ok(None);
    };
    let trimmed = js::trim(text);
    if trimmed.is_empty()
        || trimmed.starts_with('<')
        || trimmed.starts_with('#')
        || trimmed.starts_with("Caveat:")
    {
        return Ok(None);
    }
    let line = trimmed.split('\n').next().unwrap_or_default();
    if line.is_empty() {
        return Ok(None);
    }
    if line.encode_utf16().count() <= SESSION_LABEL_MAX {
        return Ok(Some(line.to_owned()));
    }
    let cut = js::slice_utf16(line, SESSION_LABEL_MAX - 1);
    // The original keeps the lone high half of a pair its cut splits.
    if cut.encode_utf16().count() != SESSION_LABEL_MAX - 1 {
        return Err(Unreproduced("a session label cut inside a surrogate pair"));
    }
    Ok(Some(format!("{cut}…")))
}

/// `isTypedPrompt`.
fn is_typed_prompt(text: Option<&Value>) -> bool {
    let Some(Value::String(text)) = text else {
        return false;
    };
    let trimmed = js::trim(text);
    !trimmed.is_empty() && !trimmed.starts_with('<') && !trimmed.starts_with("Caveat:")
}

/// `entryTimestamp(raw, mtimeMs)`: a parseable time not past now + 26 h, else the mtime.
fn entry_timestamp(raw: Option<&Value>, mtime_ms: f64, now_ms: f64) -> Result<f64, Unreproduced> {
    if !truthy(raw) {
        return Ok(mtime_ms);
    }
    let Some(Value::String(raw)) = raw else {
        return Err(Unreproduced("a transcript timestamp that is not a string"));
    };
    // `Date.parse` also reads local and legacy forms, which `parse_iso` does not.
    let parsed = js::parse_iso(raw).ok_or(Unreproduced("a timestamp that is not ISO"))? as f64;
    Ok(if parsed <= now_ms + FUTURE_SKEW_MS {
        parsed
    } else {
        mtime_ms
    })
}

/// `typeof content === "string" ? content : content?.find((b) => b.type === "text")?.text`;
/// `Err` where that throws (`find` on a non-array, `.type` of a `null` block).
fn content_text(content: Option<&Value>) -> Result<Option<&Value>, ()> {
    match content {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(_)) => Ok(content),
        Some(Value::Array(blocks)) => {
            for block in blocks {
                if block.is_null() {
                    return Err(());
                }
                if get(Some(block), "type").and_then(Value::as_str) == Some("text") {
                    return Ok(get(Some(block), "text"));
                }
            }
            Ok(None)
        }
        Some(_) => Err(()),
    }
}

/// A template literal's `${value}` for a JSON value that is not `null`.
fn template_string(value: &Value) -> Result<String, Unreproduced> {
    Ok(match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => js::number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Object(_) => "[object Object]".into(),
        Value::Null | Value::Array(_) => {
            return Err(Unreproduced("a message id that is an array"));
        }
    })
}

/// `entriesByMessage`: one entry per dedupe key, at the key's first position, last one kept.
#[derive(Default)]
struct Messages {
    at: HashMap<String, usize>,
    entries: Vec<Entry>,
}

impl Messages {
    fn set(&mut self, key: String, entry: Entry) {
        match self.at.get(&key) {
            Some(&i) => self.entries[i] = entry,
            None => {
                self.at.insert(key, self.entries.len());
                self.entries.push(entry);
            }
        }
    }
}

/// `parseClaudeLogFile` with labels and prompt counts on, as `collectUsageEntries` calls it.
fn parse_claude_log_file(
    file: &LogFile,
    by_message: &mut Messages,
    cutoff_ms: f64,
    now_ms: f64,
    out: &mut Collected,
    seen_prompts: &mut HashSet<String>,
) -> Result<(), Unreproduced> {
    let session_id = session_id_for_file(&file.path);
    for_each_line(&file.path, |line| {
        let want_label = !out.session_labels.contains_key(&session_id);
        // Tool results are user lines too, and the largest ones: never parsed.
        let prompt_line =
            line.contains(r#""type":"user""#) && !line.contains(r#""type":"tool_result""#);
        if !line.contains(r#""assistant""#)
            && !(want_label && line.contains(r#""user""#))
            && !prompt_line
        {
            return Ok(Flow::Next);
        }
        let Some(parsed) = parse_line(line)? else {
            return Ok(Flow::Next);
        };
        let parsed = Some(&parsed);
        let message = get(parsed, "message");
        let read = ["type", "uuid", "requestId", "timestamp", "cwd"].map(|k| get(parsed, k));
        let read_message = ["id", "model", "content", "usage"].map(|k| get(message, k));
        lone_surrogate_in(line, &[read.as_slice(), read_message.as_slice()].concat())?;
        let kind = get(parsed, "type").and_then(Value::as_str);
        let is_meta = truthy(get(parsed, "isMeta"));
        if want_label && kind == Some("user") && !is_meta {
            let Ok(text) = content_text(get(message, "content")) else {
                return Ok(Flow::StopFile);
            };
            if let Some(label) = to_session_label(text)? {
                out.session_labels
                    .insert(session_id.clone(), Value::String(label));
            }
        }
        if kind == Some("user") && !is_meta && !truthy(get(parsed, "isSidechain")) {
            let Ok(text) = content_text(get(message, "content")) else {
                return Ok(Flow::StopFile);
            };
            if is_typed_prompt(text)
                && entry_timestamp(get(parsed, "timestamp"), file.mtime_ms, now_ms)? >= cutoff_ms
            {
                let key = match get(parsed, "uuid") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.as_str()).filter(|s| !s.is_empty()),
                    Some(v) if !truthy(Some(v)) => None,
                    Some(_) => return Err(Unreproduced("a prompt uuid that is not a string")),
                };
                if !key.is_some_and(|k| seen_prompts.contains(k)) {
                    if let Some(k) = key {
                        seen_prompts.insert(k.to_owned());
                    }
                    let count = out.prompt_counts.get(&session_id).and_then(Value::as_u64);
                    out.prompt_counts
                        .insert(session_id.clone(), Value::from(count.unwrap_or(0) + 1));
                }
            }
        }
        if kind != Some("assistant") {
            return Ok(Flow::Next);
        }
        let usage = get(message, "usage");
        let model = get(message, "model");
        if !truthy(usage) || !truthy(model) {
            return Ok(Flow::Next);
        }
        let Some(Value::String(model)) = model else {
            return Err(Unreproduced("a model that is not a string"));
        };
        if model == "<synthetic>" {
            return Ok(Flow::Next);
        }
        let timestamp_ms = entry_timestamp(get(parsed, "timestamp"), file.mtime_ms, now_ms)?;
        if timestamp_ms < cutoff_ms {
            return Ok(Flow::Next);
        }
        let cache_write_total = num(get(usage, "cache_creation_input_tokens"));
        let split = get(usage, "cache_creation");
        let write_5m = num(get(split, "ephemeral_5m_input_tokens"));
        let write_1h = num(get(split, "ephemeral_1h_input_tokens"));
        let entry = Entry {
            agent: "claude",
            model: model.clone(),
            timestamp_ms,
            cwd: get(parsed, "cwd")
                .and_then(Value::as_str)
                .map(str::to_owned),
            session_id: session_id.clone(),
            uncached_input: num(get(usage, "input_tokens")),
            cached_input: num(get(usage, "cache_read_input_tokens")),
            cache_write_5m: if write_5m + write_1h > 0.0 {
                write_5m
            } else {
                cache_write_total
            },
            cache_write_1h: write_1h,
            output: num(get(usage, "output_tokens")),
            reasoning_output: num(get(get(usage, "output_tokens_details"), "thinking_tokens")),
            cost_usd: None,
        };
        let part = |v: Option<&Value>| match v {
            None | Some(Value::Null) => Ok(String::new()),
            Some(v) => template_string(v),
        };
        let key = format!(
            "{}|{}",
            part(get(message, "id"))?,
            part(get(parsed, "requestId"))?
        );
        if key == "|" {
            out.entries.push(entry);
        } else {
            by_message.set(key, entry);
        }
        Ok(Flow::Next)
    })
}

/// `parseCodexLogFile` with labels on, as `collectUsageEntries` calls it.
fn parse_codex_log_file(
    file: &LogFile,
    cutoff_ms: f64,
    now_ms: f64,
    out: &mut Collected,
) -> Result<(), Unreproduced> {
    let session_id = session_id_for_file(&file.path);
    let mut model: Option<String> = None;
    let mut cwd: Option<String> = None;
    // Consecutive identical deltas are one event Codex re-emitted.
    let mut previous_signature: Option<String> = None;
    for_each_line(&file.path, |line| {
        let want_label = !out.session_labels.contains_key(&session_id);
        let is_context = line.contains(r#""turn_context""#) || line.contains(r#""session_meta""#);
        if !is_context
            && !line.contains(r#""token_count""#)
            && !(want_label && line.contains(r#""user_message""#))
        {
            return Ok(Flow::Next);
        }
        let Some(parsed) = parse_line(line)? else {
            return Ok(Flow::Next);
        };
        let parsed = Some(&parsed);
        let payload = get(parsed, "payload");
        let usage = get(get(payload, "info"), "last_token_usage");
        let mut read = ["type", "model", "cwd", "message"]
            .map(|k| get(payload, k))
            .to_vec();
        read.extend([get(parsed, "type"), get(parsed, "timestamp"), usage]);
        lone_surrogate_in(line, &read)?;
        let payload_type = get(payload, "type").and_then(Value::as_str);
        if want_label && payload_type == Some("user_message") {
            if let Some(label) = to_session_label(get(payload, "message"))? {
                out.session_labels
                    .insert(session_id.clone(), Value::String(label));
            }
            return Ok(Flow::Next);
        }
        let kind = get(parsed, "type").and_then(Value::as_str);
        if kind == Some("turn_context") || kind == Some("session_meta") {
            if let Some(m) = get(payload, "model").and_then(Value::as_str) {
                model = Some(m.to_owned());
            }
            if let Some(c) = get(payload, "cwd").and_then(Value::as_str) {
                cwd = Some(c.to_owned());
            }
            return Ok(Flow::Next);
        }
        if payload_type != Some("token_count") {
            return Ok(Flow::Next);
        }
        if !truthy(usage) {
            return Ok(Flow::Next);
        }
        // `JSON.stringify(usage)`: keys in JavaScript's order, numbers as JavaScript writes them.
        let signature = js::stringify_pretty(usage.unwrap_or(&Value::Null));
        if previous_signature.as_ref() == Some(&signature) {
            return Ok(Flow::Next);
        }
        previous_signature = Some(signature);
        let timestamp_ms = entry_timestamp(get(parsed, "timestamp"), file.mtime_ms, now_ms)?;
        if timestamp_ms < cutoff_ms {
            return Ok(Flow::Next);
        }
        let input = num(get(usage, "input_tokens"));
        let cached = num(get(usage, "cached_input_tokens"));
        out.entries.push(Entry {
            agent: "codex",
            model: model.clone().unwrap_or_else(|| "unknown".into()),
            timestamp_ms,
            cwd: cwd.clone(),
            session_id: session_id.clone(),
            uncached_input: (input - cached).max(0.0),
            cached_input: cached,
            cache_write_5m: num(get(usage, "cache_write_input_tokens")),
            cache_write_1h: 0.0,
            output: num(get(usage, "output_tokens")),
            reasoning_output: num(get(usage, "reasoning_output_tokens")),
            cost_usd: None,
        });
        Ok(Flow::Next)
    })
}

// ---------------------------------------------------------------------------------------------
// The procedures' work (usage.ts `history` and `leaderboardPayload`)
// ---------------------------------------------------------------------------------------------

/// What both procedures read from the host: the home, `CLAUDE_CONFIG_DIR` and the environment.
pub(super) struct Host {
    pub home: String,
    pub claude_config_dir: Option<String>,
    pub env: Env,
}

thread_local! {
    /// The stop flag of the scan running on this blocking thread, installed by [`scan`].
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Ends a scan whose read was given up at its timeout, as the original's worker is shut down
/// then; checked before each file or folder the walk opens.
pub(super) fn stopped() -> Result<(), Unreproduced> {
    let stop = STOP.with_borrow(|flag| flag.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)));
    if stop {
        Err(Unreproduced("a scan whose read was given up"))
    } else {
        Ok(())
    }
}

/// Raises a scan's stop flag when its read ends, also when the read is dropped at its timeout.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Takes the stop flag off a blocking thread, which later runs other work.
struct ClearStop;

impl Drop for ClearStop {
    fn drop(&mut self) {
        STOP.set(None);
    }
}

/// The blocking scan, with Cursor's events fetched alongside it as the original's collectors
/// run together; `None` hands the call to the original.
async fn scan<T: Send + 'static>(
    host: Host,
    cutoff: f64,
    now: f64,
    work: impl FnOnce(&Sources<'_>) -> Result<T, Unreproduced> + Send + 'static,
) -> Option<T> {
    let stop = Arc::new(AtomicBool::new(false));
    let _stop = StopOnDrop(stop.clone());
    let (send, events) = std::sync::mpsc::sync_channel(1);
    let (env, home) = (host.env.clone(), host.home.clone());
    let walk = tokio::task::spawn_blocking(move || {
        STOP.set(Some(stop));
        let _clear = ClearStop;
        let events = Mutex::new(Some(events));
        let cursor_events = || {
            let taken = events.lock().unwrap_or_else(|e| e.into_inner()).take();
            // A closed channel: the read was given up while the walk waited.
            taken
                .and_then(|events| events.recv().ok())
                .unwrap_or(Err(Unreproduced("a Cursor read that was given up")))
        };
        let sources = Sources {
            home: &host.home,
            claude_config_dir: host.claude_config_dir.as_deref(),
            env: &host.env,
            cursor_events: &cursor_events,
        };
        work(&sources).ok()
    });
    let _ = send.send(cursor::fetch_events(&env, &home, cutoff, now).await);
    walk.await.ok().flatten()
}

/// The original's worker gives up on a read after this (`timeoutMs: 110_000`).
const READ_TIMEOUT: Duration = Duration::from_secs(110);

/// The original worker task's name (`usage/history`, `usage/leaderboard-payload`) and window.
type Key = (&'static str, u32);
type Pending = Shared<BoxFuture<'static, Result<Option<Value>, TimedOut>>>;

/// A read given up after [`READ_TIMEOUT`]: the message of the original's `WorkerTaskError`,
/// which reaches the client as an internal error.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TimedOut(pub String);

/// The `usage.history` and `usage.leaderboardPayload` reads in flight, by procedure and window.
#[derive(Default)]
pub(super) struct InFlight(Mutex<HashMap<Key, Pending>>);

impl InFlight {
    fn calls(&self) -> std::sync::MutexGuard<'_, HashMap<Key, Pending>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Takes a finished read out of [`InFlight`], also when it panicked.
struct Done(Arc<super::State>, Key);

impl Drop for Done {
    fn drop(&mut self) {
        self.0.history.calls().remove(&self.1);
    }
}

/// The original's worker strategy `coalesce` with `dedupeKey` `usage-history:<days>` and the
/// like: a call joins the read already running for its procedure and window, which runs to
/// the end even when no caller waits any more, or until its timeout ends it.
async fn coalesced(
    ctx: &super::super::Ctx,
    key: Key,
    read: impl Future<Output = Option<Value>> + Send + 'static,
) -> Result<Option<Value>, TimedOut> {
    let state = ctx.usage_state.clone();
    let pending = state
        .history
        .calls()
        .entry(key)
        .or_insert_with(|| {
            let done = Done(state.clone(), key);
            let task = tokio::spawn(async move {
                let _done = done;
                tokio::time::timeout(READ_TIMEOUT, read).await.map_err(|_| {
                    let ms = READ_TIMEOUT.as_millis();
                    TimedOut(format!(
                        "[usage-worker] Task \"{}\" timed out after {ms}ms",
                        key.0
                    ))
                })
            });
            async move { task.await.unwrap_or(Ok(None)) }
                .boxed()
                .shared()
        })
        .clone();
    pending.await
}

/// `usage.history`'s answer: `prepare`'s cwd labels from host.db, then `computeUsageHistory`.
pub(super) async fn history(
    ctx: &super::super::Ctx,
    host: Host,
    days: u32,
) -> Result<Option<Value>, TimedOut> {
    let owned = ctx.clone();
    coalesced(ctx, ("usage/history", days), async move {
        let labels = super::super::read_db(&owned, |db| Ok(aggregate::read_cwd_labels(db)))
            .await?
            .ok()?;
        let now = super::now_ms();
        let cutoff = aggregate::LocalTime::new().ok()?.cutoff(now, days).ok()?;
        scan(host, cutoff, now, move |sources| {
            let clock = aggregate::LocalTime::new()?;
            aggregate::usage_history(sources, days, &labels, now, &clock)
        })
        .await
    })
    .await
}

/// `usage.leaderboardPayload`'s answer: `countAgentPrsByDay` from host.db, then
/// `computeLeaderboardPayload`, both at one `Date.now()`.
pub(super) async fn leaderboard_payload(
    ctx: &super::super::Ctx,
    host: Host,
    days: u32,
) -> Result<Option<Value>, TimedOut> {
    let owned = ctx.clone();
    coalesced(ctx, ("usage/leaderboard-payload", days), async move {
        let now = super::now_ms();
        let prs = super::super::read_db(&owned, move |db| {
            Ok(leaderboard::count_agent_prs_by_day(db, days, now))
        })
        .await?
        .ok()?;
        let cutoff = leaderboard::utc_midnight_cutoff(days, now);
        scan(host, cutoff, now, move |sources| {
            let collected = collect(sources, f64::from(days), cutoff, now, &[])?;
            leaderboard::leaderboard_payload(&collected, &prs)
        })
        .await
    })
    .await
}

mod aggregate;
mod collectors;
mod cursor;
mod leaderboard;
mod pricing;
mod stores;

#[cfg(test)]
mod tests;
