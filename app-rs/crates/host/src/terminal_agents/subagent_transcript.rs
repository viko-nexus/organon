//! A subagent's transcript as its pane shows it (host-service
//! `terminal-agents/subagent-transcript.ts` and the parsers in `subagent-harnesses/`): Claude's
//! `subagents/agent-<id>.jsonl` records and Codex's child rollout items, folded into one list.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::FileExt;

use serde::Serialize;
use serde_json::Value;

/// `SubagentTranscriptEntry`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    /// `user`, `assistant`, `thinking`, `tool_call` or `tool_result`.
    pub kind: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The harness's own id that ties a tool call to its result, when the record has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// `Some(true)` when the harness marked a tool result as an error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
}

/// `SubagentTranscript`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The file's size when read; the pane polls on a change.
    pub size: u64,
    pub mtime_ms: f64,
}

/// The pane wants the recent story: a large file is read from this far before its end.
const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ENTRY_CHARS: usize = 4000;
const MAX_META_BYTES: u64 = 1024 * 1024;

/// `clip`. shortcut: counts code points where host-service counts UTF-16 units, so text with
/// many emoji keeps a little more.
pub fn clip(text: &str) -> String {
    match text.char_indices().nth(MAX_ENTRY_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// `asString`. shortcut: a non-string is `serde_json`'s text, which writes a float such as `1.0`
/// where `JSON.stringify` writes `1`.
fn as_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn timestamp(record: &Value) -> Option<i64> {
    record
        .get("timestamp")?
        .as_str()
        .and_then(crate::js::parse_iso)
}

fn trimmed(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(crate::js::trim)
        .filter(|s| !s.is_empty())
}

/// `summarizeToolInput`: a short summary of a tool call's input.
pub fn summarize_tool_input(input: Option<&Value>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    if let Value::String(text) = input {
        return match serde_json::from_str::<Value>(text) {
            Ok(parsed) => summarize_tool_input(Some(&parsed)),
            Err(_) => clip(text),
        };
    }
    let Value::Object(fields) = input else {
        return clip(&as_string(Some(input)));
    };
    for key in [
        "command",
        "cmd",
        "file_path",
        "path",
        "pattern",
        "query",
        "url",
        "prompt",
        "description",
    ] {
        match fields.get(key) {
            Some(Value::String(s)) if !crate::js::trim(s).is_empty() => return clip(s),
            // Codex's shell tool passes argv as an array.
            Some(Value::Array(parts))
                if !parts.is_empty() && parts.iter().all(Value::is_string) =>
            {
                let argv: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
                return clip(&argv.join(" "));
            }
            _ => {}
        }
    }
    clip(&as_string(Some(input)))
}

/// `readTranscriptTail`: at most the last 2 MiB, the partial first line of a cut read dropped.
/// None when the file does not exist yet.
pub fn read_tail(path: &str) -> Option<(String, u64, f64)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    // A FIFO or device under home would block the open; only a regular file is read.
    let file = File::open(path).ok()?;
    let size = meta.len();
    let start = size.saturating_sub(MAX_READ_BYTES);
    let mut buffer = vec![0; usize::try_from(size - start).ok()?];
    // The child appends between the stat and the read; the bytes read are what count.
    let mut read = 0;
    while read < buffer.len() {
        match file.read_at(&mut buffer[read..], start + read as u64) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(_) => return None,
        }
    }
    let mut text = String::from_utf8_lossy(&buffer[..read]).into_owned();
    if start > 0 {
        let cut = text.find('\n').map_or(0, |at| at + 1);
        text.drain(..cut);
    }
    Some((text, size, crate::node_path::mtime_ms(&meta)))
}

fn objects(text: &str) -> impl Iterator<Item = (usize, Value)> + '_ {
    text.split('\n').enumerate().filter_map(|(i, line)| {
        if crate::js::trim(line).is_empty() {
            return None;
        }
        serde_json::from_str::<Value>(line)
            .ok()
            .filter(Value::is_object)
            .map(|v| (i + 1, v))
    })
}

/// Text of a content block list, or the content itself when it is a string.
fn blocks_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `parseClaudeSubagentTranscript`.
pub fn parse_claude(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (line, record) in objects(text) {
        let Some(message) = record.get("message").filter(|m| m.is_object()) else {
            continue;
        };
        let speaker = match record.get("type").and_then(Value::as_str) {
            Some("assistant") => "assistant",
            Some("user") => "user",
            _ => continue,
        };
        let base = record
            .get("uuid")
            .and_then(Value::as_str)
            .map_or_else(|| format!("line-{line}"), str::to_owned);
        let at = timestamp(&record);
        let entry = |id: String, kind, text: String, tool_name| Entry {
            id,
            kind,
            text,
            tool_name,
            call_id: None,
            is_error: None,
            timestamp: at,
        };
        let call =
            |block: &Value, key: &str| block.get(key).and_then(Value::as_str).map(str::to_owned);
        match message.get("content") {
            Some(Value::String(content)) => {
                if !crate::js::trim(content).is_empty() {
                    entries.push(entry(base, speaker, clip(content), None));
                }
            }
            Some(Value::Array(blocks)) => {
                for (index, block) in blocks.iter().enumerate() {
                    if !block.is_object() {
                        continue;
                    }
                    let id = format!("{base}:{index}");
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(body) = trimmed(block.get("text")) {
                                entries.push(entry(id, speaker, clip(body), None));
                            }
                        }
                        Some("thinking") => {
                            if let Some(body) = trimmed(block.get("thinking")) {
                                entries.push(entry(id, "thinking", clip(body), None));
                            }
                        }
                        Some("tool_use") => {
                            let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
                            let summary = summarize_tool_input(block.get("input"));
                            entries.push(Entry {
                                call_id: call(block, "id"),
                                ..entry(id, "tool_call", summary, Some(name.to_owned()))
                            });
                        }
                        Some("tool_result") => {
                            let body = blocks_text(block.get("content"));
                            entries.push(Entry {
                                call_id: call(block, "tool_use_id"),
                                is_error: block
                                    .get("is_error")
                                    .and_then(Value::as_bool)
                                    .filter(|e| *e),
                                ..entry(id, "tool_result", clip(crate::js::trim(&body)), None)
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    entries
}

/// Text of a Codex content list (`input_text` / `output_text`), or the content when a string.
fn codex_text(content: Option<&Value>) -> String {
    blocks_text(content)
}

/// `parseCodexRolloutTranscript`: the entries and the child's nickname and agent path.
pub fn parse_codex(text: &str) -> (Vec<Entry>, Option<String>) {
    let mut entries = Vec::new();
    let mut description = None;
    for (line, record) in objects(text) {
        let Some(payload) = record.get("payload").filter(|p| p.is_object()) else {
            continue;
        };
        let at = timestamp(&record);
        let id = payload
            .get("id")
            .and_then(Value::as_str)
            .map_or_else(|| format!("line-{line}"), str::to_owned);
        let field = |k: &str| payload.get(k).and_then(Value::as_str);
        match record.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                let parts: Vec<&str> = [field("agent_nickname"), field("agent_path")]
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .collect();
                description = (!parts.is_empty()).then(|| parts.join(" · "));
                continue;
            }
            Some("response_item") => {}
            _ => continue,
        }
        let call_id = field("call_id").map(str::to_owned);
        let mut push = |kind, text: String, tool_name: Option<String>| {
            // Only a tool call and its output carry a call_id.
            let call_id = matches!(kind, "tool_call" | "tool_result")
                .then(|| call_id.clone())
                .flatten();
            entries.push(Entry {
                id: id.clone(),
                kind,
                text,
                tool_name,
                call_id,
                is_error: None,
                timestamp: at,
            });
        };
        match field("type") {
            Some("message") => {
                let body = codex_text(payload.get("content"));
                let body = crate::js::trim(&body);
                if body.is_empty() {
                    continue;
                }
                match field("role") {
                    Some("assistant") => push("assistant", clip(body), None),
                    Some("user") => push("user", clip(body), None),
                    _ => {}
                }
            }
            Some("agent_message") => {
                let body = codex_text(payload.get("content"));
                let body = crate::js::trim(&body);
                if body.is_empty() {
                    continue;
                }
                let text = match field("author").filter(|a| !a.is_empty()) {
                    Some(author) => format!("{author}: {body}"),
                    None => body.to_owned(),
                };
                push("user", clip(&text), None);
            }
            Some("reasoning") => {
                let summary = match payload.get("summary") {
                    Some(Value::Array(parts)) => parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                if !crate::js::trim(&summary).is_empty() {
                    push("thinking", clip(&summary), None);
                }
            }
            Some("function_call" | "custom_tool_call") => {
                let input = payload
                    .get("arguments")
                    .filter(|a| !a.is_null())
                    .or_else(|| payload.get("input"));
                let name = field("name").unwrap_or("tool").to_owned();
                push("tool_call", summarize_tool_input(input), Some(name));
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let mut body = as_string(payload.get("output"));
                if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(&body)
                    && let Some(Value::String(output)) = parsed.get("output")
                {
                    body = output.clone();
                }
                push("tool_result", clip(crate::js::trim(&body)), None);
            }
            _ => {}
        }
    }
    (entries, description)
}

/// The generic harness's parser: Claude's when the first record carries a `message`, Codex's
/// when it carries a `payload`.
pub fn parse_generic(text: &str) -> (Vec<Entry>, Option<String>) {
    for (_, record) in objects(text) {
        if record.get("message").is_some_and(Value::is_object) {
            return (parse_claude(text), None);
        }
        if record.get("payload").is_some_and(Value::is_object) {
            return parse_codex(text);
        }
    }
    (Vec::new(), None)
}

/// Claude's `agent-<id>.meta.json` sidecar carries the task's description.
pub fn claude_description(path: &str) -> Option<String> {
    let meta = match path.strip_suffix(".jsonl") {
        Some(stem) => format!("{stem}.meta.json"),
        None => path.to_owned(),
    };
    let mut text = String::new();
    // The sidecar is a few bytes; a huge file at that name is not one.
    File::open(meta)
        .ok()?
        .take(MAX_META_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value.get("description")?.as_str().map(str::to_owned)
}
