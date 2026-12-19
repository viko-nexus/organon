//! The agent CLIs' own session stores (host-service `terminal-agents/harness-sessions/`): where
//! Claude and Codex keep a session's file and how to read its conversation back for a handoff,
//! and whether Claude, Codex, OpenCode or Pi still keep a session for a resume or a fork.
//!
//! Every read here is blocking file work, and a session file can run to hundreds of megabytes:
//! callers run it in `spawn_blocking`, as host-service runs it on a worker.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use super::is_trusted_transcript_path;

/// `HarnessSessionRef`: everything known about where one session might live.
#[derive(Clone, Debug, Default)]
pub struct SessionRef {
    pub agent_id: Option<String>,
    pub session_id: Option<String>,
    pub worktree_path: Option<String>,
    /// The file the agent's own hook said it writes this session to.
    pub reported_path: Option<String>,
    /// The launch env, so a pinned account is read from its own folder.
    pub env: HashMap<String, String>,
}

/// `HarnessSessionQuery`.
struct Query<'a> {
    session: &'a str,
    worktree: Option<&'a str>,
    env: &'a HashMap<String, String>,
    home: &'a str,
}

/// `toSessionQuery`: the agent and a query, when the session id is safe to put in a path.
fn query<'a>(r: &'a SessionRef, home: &'a str) -> Option<(&'a str, Query<'a>)> {
    static SAFE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").expect("valid"));
    let agent = r.agent_id.as_deref().filter(|a| !a.is_empty())?;
    let session = r.session_id.as_deref().filter(|s| SAFE.is_match(s))?;
    Some((
        agent,
        Query {
            session,
            worktree: r.worktree_path.as_deref(),
            env: &r.env,
            home,
        },
    ))
}

fn is_file(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file())
}

fn env_dir(env: &HashMap<String, String>, key: &str) -> Option<String> {
    env.get(key)
        .map(|v| crate::js::trim(v).to_owned())
        .filter(|v| !v.is_empty())
}

/// Ordered and without repeats, as `new Set([...])` keeps them.
fn unique(roots: [String; 2]) -> Vec<String> {
    let [first, second] = roots;
    if first == second {
        vec![first]
    } else {
        vec![first, second]
    }
}

// --- Claude ---

const MAX_PROJECT_DIRS_SCANNED: usize = 5000;
const PROJECT_DIR_MAX_LENGTH: usize = 200;

/// `claudeProjectDirName`: the working directory, NFC, with every non-alphanumeric UTF-16 unit
/// as `-`, cut at 200 with a hash of the whole path appended.
pub fn claude_project_dir_name(worktree: &str) -> String {
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(worktree);
    let trimmed = match nfc.char_indices().next() {
        Some((_, first)) => {
            let rest = nfc[first.len_utf8()..].trim_end_matches(['/', '\\']);
            format!("{first}{rest}")
        }
        None => String::new(),
    };
    let units: Vec<u16> = trimmed.encode_utf16().collect();
    let encoded: String = units
        .iter()
        .map(|&u| match u8::try_from(u) {
            Ok(b) if b.is_ascii_alphanumeric() => char::from(b),
            _ => '-',
        })
        .collect();
    if encoded.len() <= PROJECT_DIR_MAX_LENGTH {
        return encoded;
    }
    let mut hash: i32 = 0;
    for &u in &units {
        hash = (hash << 5).wrapping_sub(hash).wrapping_add(i32::from(u));
    }
    format!(
        "{}-{}",
        &encoded[..PROJECT_DIR_MAX_LENGTH],
        base36(hash.unsigned_abs())
    )
}

fn base36(mut n: u32) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn claude_default(home: &str) -> String {
    format!("{home}/.claude")
}

fn claude_root(q: &Query) -> String {
    env_dir(q.env, "CLAUDE_CONFIG_DIR").unwrap_or_else(|| claude_default(q.home))
}

fn project_dir(root: &str, worktree: &str) -> String {
    let resolved = std::fs::canonicalize(worktree)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| worktree.to_owned());
    crate::node_path::join(&[root, "projects", &claude_project_dir_name(&resolved)])
}

fn layout_path(root: &str, q: &Query) -> Option<String> {
    let path = crate::node_path::join(&[
        &project_dir(root, q.worktree?),
        &format!("{}.jsonl", q.session),
    ]);
    is_file(&path).then_some(path)
}

/// `searchProjects`: `<id>.jsonl` in any project folder. `complete` is false when the scan hit
/// its cap or the folder is unreadable, and a miss then proves nothing.
fn search_projects(root: &str, file: &str) -> (Option<String>, bool) {
    let projects = crate::node_path::join(&[root, "projects"]);
    let Ok(entries) = std::fs::read_dir(&projects) else {
        return (None, false);
    };
    let names: Vec<String> = entries
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    for name in names.iter().take(MAX_PROJECT_DIRS_SCANNED) {
        let candidate = crate::node_path::join(&[&projects, name, file]);
        if is_file(&candidate) {
            return (Some(candidate), true);
        }
    }
    (None, names.len() <= MAX_PROJECT_DIRS_SCANNED)
}

/// The launch env's store first, then the default one: a session started before the account
/// switched keeps writing where it began.
fn claude_locate(q: &Query) -> Option<String> {
    let file = format!("{}.jsonl", q.session);
    unique([claude_root(q), claude_default(q.home)])
        .into_iter()
        .find_map(|root| layout_path(&root, q).or_else(|| search_projects(&root, &file).0))
}

/// Only the launch env's store: that is where a relaunch looks.
fn claude_has_session(q: &Query) -> Option<bool> {
    let root = claude_root(q);
    if !Path::new(&root).exists() {
        return None;
    }
    if layout_path(&root, q).is_some() {
        return Some(true);
    }
    let (found, complete) = search_projects(&root, &format!("{}.jsonl", q.session));
    if found.is_some() {
        return Some(true);
    }
    // Absence counts only when the whole store was searched and the worktree's own project
    // folder is there to have held the file.
    let worktree = q.worktree.filter(|_| complete)?;
    Path::new(&project_dir(&root, worktree))
        .exists()
        .then_some(false)
}

fn text_of(v: &Value) -> Option<&str> {
    v.as_str().map(crate::js::trim).filter(|s| !s.is_empty())
}

fn claude_turns(raw: &str) -> Vec<String> {
    let mut turns = Vec::new();
    for line in raw.split('\n').filter(|l| !l.is_empty()) {
        // A partly written last line, or one the tail cut, is skipped.
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = event.get("type").and_then(Value::as_str);
        // Claude records a prompt sent to a busy session as an attachment once it is consumed.
        if kind == Some("attachment") {
            let a = event.get("attachment");
            let field = |k: &str| a.and_then(|a| a.get(k)).and_then(Value::as_str);
            if field("type") == Some("queued_command")
                && field("commandMode") == Some("prompt")
                && let Some(prompt) = a.and_then(|a| a.get("prompt")).and_then(text_of)
            {
                turns.push(format!("User: {prompt}"));
            }
            continue;
        }
        let who = match kind {
            Some("user") => "User",
            Some("assistant") => "Assistant",
            _ => continue,
        };
        let content = event.get("message").and_then(|m| m.get("content"));
        let text = match content {
            Some(Value::String(_)) => content.and_then(text_of).map(str::to_owned),
            Some(Value::Array(blocks)) => {
                let parts: Vec<&str> = blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(text_of))
                    .collect();
                (!parts.is_empty()).then(|| parts.join("\n"))
            }
            _ => None,
        };
        if let Some(text) = text {
            turns.push(format!("{who}: {text}"));
        }
    }
    turns
}

// --- Codex ---

const MAX_DIRS_VISITED: usize = 2000;

/// Setup Codex sends as user messages; none of it is the user speaking.
const INJECTED_USER_PREFIXES: [&str; 5] = [
    "# AGENTS.md instructions",
    "<environment_context>",
    "<recommended_plugins>",
    "<skill>",
    "<user_instructions>",
];

fn codex_default(home: &str) -> String {
    format!("{home}/.codex")
}

fn codex_home(q: &Query) -> String {
    env_dir(q.env, "CODEX_HOME").unwrap_or_else(|| codex_default(q.home))
}

/// `findRollout`: `rollout-<time>-<id>[_<rollout>].jsonl` under `sessions/YYYY/MM/DD`, newest
/// names first. `complete` is false when the walk hit its cap or the store is missing. An
/// unreadable folder is an error, as `readdirSync` throws.
fn find_rollout(home: &str, session: &str, compressed: bool) -> io::Result<(Option<String>, bool)> {
    let root = crate::node_path::join(&[home, "sessions"]);
    if !Path::new(&root).exists() {
        return Ok((None, false));
    }
    let names = Regex::new(&format!(
        r"-{session}(?:_[A-Za-z0-9_-]+)?\.jsonl{}$",
        if compressed { r"(?:\.zst)?" } else { "" }
    ))
    .map_err(io::Error::other)?;
    let mut stack = vec![root];
    let mut visited = 0;
    while let Some(dir) = stack.pop() {
        if visited >= MAX_DIRS_VISITED {
            return Ok((None, false));
        }
        visited += 1;
        let mut entries: Vec<(String, bool)> = std::fs::read_dir(&dir)?
            .map(|e| {
                let e = e?;
                Ok((
                    e.file_name().to_string_lossy().into_owned(),
                    e.file_type()?.is_dir(),
                ))
            })
            .collect::<io::Result<_>>()?;
        entries.sort_by(|a, b| crate::js::locale_compare(&b.0, &a.0));
        if let Some((name, _)) = entries
            .iter()
            .find(|(name, dir)| !dir && names.is_match(name))
        {
            return Ok((Some(crate::node_path::join(&[&dir, name])), true));
        }
        stack.extend(
            entries
                .iter()
                .rev()
                .filter(|(_, is_dir)| *is_dir)
                .map(|(name, _)| crate::node_path::join(&[&dir, name])),
        );
    }
    Ok((None, true))
}

fn codex_locate(q: &Query) -> io::Result<Option<String>> {
    for home in unique([codex_home(q), codex_default(q.home)]) {
        if let (Some(found), _) = find_rollout(&home, q.session, false)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn codex_has_session(q: &Query) -> io::Result<Option<bool>> {
    let home = codex_home(q);
    if !Path::new(&crate::node_path::join(&[&home, "sessions"])).exists() {
        return Ok(None);
    }
    Ok(match find_rollout(&home, q.session, true)? {
        (Some(_), _) => Some(true),
        (None, complete) => complete.then_some(false),
    })
}

fn codex_turns(raw: &str) -> Vec<String> {
    let mut turns = Vec::new();
    for line in raw.split('\n').filter(|l| !l.is_empty()) {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        // Current rollouts wrap items in `response_item`; older ones wrote them bare.
        let item = if record.get("type").and_then(Value::as_str) == Some("response_item") {
            match record.get("payload") {
                Some(p) => p,
                None => continue,
            }
        } else {
            &record
        };
        let field = |k: &str| item.get(k).and_then(Value::as_str);
        if field("type") != Some("message") {
            continue;
        }
        let who = match field("role") {
            Some("user") => "User",
            Some("assistant") => "Assistant",
            _ => continue,
        };
        let Some(content) = item.get("content").and_then(Value::as_array) else {
            continue;
        };
        let text = content
            .iter()
            .filter(|b| {
                matches!(
                    b.get("type").and_then(Value::as_str),
                    Some("input_text" | "output_text")
                )
            })
            .filter_map(|b| b.get("text").and_then(Value::as_str).map(crate::js::trim))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty()
            || (who == "User" && INJECTED_USER_PREFIXES.iter().any(|p| text.starts_with(p)))
        {
            continue;
        }
        turns.push(format!("{who}: {text}"));
    }
    turns
}

// --- OpenCode and Pi ---

fn opencode_has_session(q: &Query) -> rusqlite::Result<Option<bool>> {
    let db = crate::node_path::join(&[q.home, ".local", "share", "opencode", "opencode.db"]);
    if !Path::new(&db).exists() {
        return Ok(None);
    }
    // Read-only but not immutable: that flag ignores the write-ahead log, so a session written a
    // moment ago would read as absent.
    let conn =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let found = conn
        .prepare("select 1 from session where id = ? limit 1")?
        .exists([q.session])?;
    Ok(Some(found))
}

/// Pi files sessions per working folder as `<time>_<id>.jsonl`.
fn pi_has_session(q: &Query) -> io::Result<Option<bool>> {
    let root = crate::node_path::join(&[q.home, ".pi", "agent", "sessions"]);
    if !Path::new(&root).exists() {
        return Ok(None);
    }
    let suffix = format!("_{}.jsonl", q.session);
    let mut visited = 0;
    for dir in std::fs::read_dir(&root)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        visited += 1;
        if visited > MAX_DIRS_VISITED + 1 {
            return Ok(None);
        }
        for entry in std::fs::read_dir(dir.path())? {
            if entry?.file_name().to_string_lossy().ends_with(&suffix) {
                return Ok(Some(true));
            }
        }
    }
    Ok(Some(false))
}

/// `hasHarnessSession`: whether the agent can still resolve the session under the ref's env.
/// None when it keeps its sessions somewhere this cannot look, or the store cannot be read;
/// callers must not read that as absence.
pub fn has_session(r: &SessionRef, home: &str) -> Option<bool> {
    let (agent, q) = query(r, home)?;
    match agent {
        "claude" => claude_has_session(&q),
        "codex" => codex_has_session(&q).ok().flatten(),
        "opencode" => opencode_has_session(&q).ok().flatten(),
        "pi" => pi_has_session(&q).ok().flatten(),
        _ => None,
    }
}

// --- Reading a session back ---

/// First bite off the end of a session file; the read widens from here.
const INITIAL_TAIL_BYTES: u64 = 4 * 1024 * 1024;
/// Past this the oldest turns go unread.
const MAX_TAIL_BYTES: u64 = 128 * 1024 * 1024;
/// How far into a reported file its session id must appear.
const REPORTED_FILE_ID_WINDOW_BYTES: u64 = 1024 * 1024;

/// `readTurnsFromTail`: the newest turns, joined, reading back only as far as `max_chars` needs.
/// One descriptor serves every read; a short read means the file changed, and the widening
/// stops with what it has. shortcut: characters are counted as code points, not UTF-16 units.
pub fn read_turns_from_tail(
    path: &str,
    max_chars: usize,
    parse: fn(&str) -> Vec<String>,
) -> Option<String> {
    // Only a regular file: a FIFO at the path would block the open.
    if !is_file(path) {
        return None;
    }
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut batches: Vec<String> = Vec::new();
    let mut chars = 0;
    let mut end = size;
    let mut window = INITIAL_TAIL_BYTES;
    let mut partial: Vec<u8> = Vec::new();
    while end > 0 {
        let start = size.saturating_sub(window);
        let mut chunk = vec![0; usize::try_from(end - start).ok()?];
        if file.read_exact_at(&mut chunk, start).is_err() {
            break;
        }
        chunk.extend_from_slice(&partial);
        let first_break = chunk.iter().position(|&b| b == b'\n');
        let complete = match (start > 0, first_break) {
            (false, _) => &chunk[..],
            (true, Some(at)) => {
                partial = chunk[..at].to_vec();
                &chunk[at + 1..]
            }
            // A line longer than the read: all of it waits for the next one.
            (true, None) => {
                partial = std::mem::take(&mut chunk);
                &[][..]
            }
        };
        let older = parse(&String::from_utf8_lossy(complete)).join("\n\n");
        if !older.is_empty() {
            chars += older.chars().count();
            batches.insert(0, older);
        }
        end = start;
        if chars >= max_chars || window >= MAX_TAIL_BYTES {
            break;
        }
        window = (window * 4).min(MAX_TAIL_BYTES);
    }
    let text = batches.join("\n\n");
    (!text.is_empty()).then_some(text)
}

/// `fileHeadIncludes`.
fn head_includes(path: &str, needle: &str, max: u64) -> bool {
    let mut head = Vec::new();
    File::open(path)
        .and_then(|f| f.take(max).read_to_end(&mut head))
        .is_ok()
        && head
            .windows(needle.len().max(1))
            .any(|w| w == needle.as_bytes())
}

/// The path the agent's own hook reported, while it is still a file that names this session.
/// The hook endpoint is unauthenticated, so the file must name the session before it is read
/// into another agent's prompt.
fn reported_file(r: &SessionRef, session: &str, home: &str) -> Option<String> {
    r.reported_path
        .clone()
        .filter(|p| !p.is_empty())
        .filter(|p| is_trusted_transcript_path(p, home))
        .filter(|p| is_file(p))
        .filter(|p| head_includes(p, session, REPORTED_FILE_ID_WINDOW_BYTES))
}

/// `HarnessTranscript`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HarnessTranscript {
    pub text: String,
    /// Which agent's store answered.
    pub harness: String,
}

/// `readHarnessTranscript`: the agent's own transcript of a session, oldest turns dropped first
/// past `max_chars`. None when the agent keeps none, the session is unknown, or the file cannot
/// be read: the caller falls back to the terminal stream.
pub fn read_transcript(r: &SessionRef, max_chars: usize, home: &str) -> Option<HarnessTranscript> {
    let (agent, q) = query(r, home)?;
    let parse: fn(&str) -> Vec<String> = match agent {
        "claude" => claude_turns,
        "codex" => codex_turns,
        _ => return None,
    };
    let reported = reported_file(r, q.session, home);
    let path = match (&reported, agent) {
        (Some(path), _) => Ok(Some(path.clone())),
        (None, "claude") => Ok(claude_locate(&q)),
        (None, _) => codex_locate(&q),
    };
    let path = match path {
        Ok(Some(path)) => path,
        Ok(None) => {
            eprintln!(
                "[harness-sessions] no transcript for {agent} session {}; falling back to the terminal stream",
                q.session
            );
            return None;
        }
        Err(error) => {
            eprintln!(
                "[harness-sessions] could not look up {agent} session {}: {error}",
                q.session
            );
            return None;
        }
    };
    if reported.is_none() {
        eprintln!(
            "[harness-sessions] {agent} session {} found without a reported path",
            q.session
        );
    }
    let text = read_turns_from_tail(&path, max_chars, parse)?;
    Some(HarnessTranscript {
        text,
        harness: agent.to_owned(),
    })
}

#[cfg(test)]
pub(super) fn turns_for_tests(agent: &str, raw: &str) -> Vec<String> {
    match agent {
        "claude" => claude_turns(raw),
        _ => codex_turns(raw),
    }
}
