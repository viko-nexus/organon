//! `organon sessions list` and `read` (commands/sessions/, lib/sessions.ts).

use organon_host_client::CliError;
use serde_json::{Map, Value, json};

use super::target::{self, text};
use super::terminals::workspace_options;
use crate::output::{Outcome, stringify, table};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

pub fn specs() -> Vec<Cmd> {
    vec![
        workspace_options(Cmd::command("list", "List chat sessions in a workspace")).opt(
            Opt::number("limit")
                .int()
                .range(1.0, 200.0)
                .desc("Maximum number of sessions to return (1-200)"),
        ),
        workspace_options(Cmd::command(
            "read",
            "Read structured events from a chat session",
        ))
        .opt(
            Opt::string("session")
                .required()
                .desc("Chat session ID to read"),
        )
        .opt(
            Opt::number("limit")
                .int()
                .range(1.0, 500.0)
                .desc("Maximum number of journal events to return (1-500)"),
        )
        .opt(Opt::string("before").desc(
            "Return events older than this cursor: the JSON nextBefore value from a previous read",
        )),
    ]
}

/// `callSessions`: a host without the `sessions` router is told to update.
fn call_sessions(failure: Failure) -> Failure {
    if target::no_procedure(&failure, "sessions.") {
        return CliError::new(
            "This host is too old for `organon sessions` — update host-service",
            Some("Update host-service or the Organon desktop app on that host"),
        )
        .into();
    }
    failure
}

/// `resolveSessionWorkspace` and one call of the sessions router.
async fn call(
    scope: &target::Scope,
    invocation: &Invocation<'_>,
    path: &str,
    input: Value,
) -> Result<Value, Failure> {
    let workspace = invocation.string("workspace").unwrap_or_default();
    let (_, host) = scope.workspace(invocation, workspace).await?;
    Ok(host
        .client
        .query(path, Some(&input), None)
        .await
        .map_err(|e| call_sessions(e.into()))?
        .unwrap_or(Value::Null))
}

fn limit(invocation: &Invocation<'_>, input: &mut Value) {
    if let Some(limit) = invocation.number("limit") {
        input["limit"] = crate::output::js_number(limit);
    }
}

pub async fn list(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let workspace = invocation.string("workspace").unwrap_or_default();
    let mut input = json!({ "workspaceId": workspace });
    limit(invocation, &mut input);
    let scope = target::resolve(env, invocation).await?;
    let data = call(&scope, invocation, "sessions.list", input).await?;
    let text = table(
        &data,
        &["sessionId", "harness", "status", "live", "title"],
        &["SESSION", "HARNESS", "STATUS", "LIVE", "TITLE"],
        &[],
    );
    Ok(Outcome::Display { data, text })
}

/// `beforeCursorSchema`: `{ epoch: non-empty string, seq: non-negative int }`, other keys dropped.
fn before_cursor(value: &str) -> Result<Value, CliError> {
    let parsed: Option<Value> = serde_json::from_str(value).ok();
    let cursor = parsed.as_ref().and_then(|json| {
        let epoch = json.get("epoch")?.as_str().filter(|e| !e.is_empty())?;
        let seq = json.get("seq")?.as_f64()?;
        (seq >= 0.0 && seq.fract() == 0.0)
            .then(|| json!({ "epoch": epoch, "seq": crate::output::js_number(seq) }))
    });
    cursor.ok_or_else(|| {
        CliError::new(
            "Invalid --before cursor",
            Some(
                r#"Pass the nextBefore value from a previous read as JSON, e.g. --before '{"epoch":"EPOCH","seq":42}'"#,
            ),
        )
    })
}

fn or<'a>(value: &'a Value, key: &str, default: &'a str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or(default)
}

/// `formatEnvelope`: one line of an event, `None` for one that shows nothing.
fn format_envelope(envelope: &Value) -> Option<String> {
    let event = &envelope["event"];
    match text(event, "type")? {
        "session" => {
            let session = &event["session"];
            Some(format!(
                "[session] {}: {}",
                or(session, "harness", "agent"),
                or(session, "status", "unknown")
            ))
        }
        "turn" => {
            let turn = &event["turn"];
            Some(
                format!(
                    "[turn {}] {}",
                    or(turn, "id", ""),
                    or(turn, "status", "unknown")
                )
                .trim()
                .to_owned(),
            )
        }
        "item" => {
            let item = event
                .get("item")
                .filter(|i| crate::output::truthy(Some(i)))?;
            let kind = text(item, "kind");
            Some(match kind {
                Some("user_message") => {
                    let parts: Vec<String> = item["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|part| {
                            if text(part, "type") == Some("text") {
                                or(part, "text", "").to_owned()
                            } else {
                                text(part, "name")
                                    .filter(|n| !n.is_empty())
                                    .map(|n| format!("[attachment: {n}]"))
                                    .unwrap_or_default()
                            }
                        })
                        .filter(|p| !p.is_empty())
                        .collect();
                    format!("[user] {}", parts.join(" ")).trim().to_owned()
                }
                Some("agent_message") => format!("[agent] {}", or(item, "text", ""))
                    .trim()
                    .to_owned(),
                Some("tool_call") => format!(
                    "[tool:{}] {} ({})",
                    or(item, "toolName", "call"),
                    or(item, "title", ""),
                    or(item, "status", "running")
                )
                .trim()
                .to_owned(),
                Some("reasoning") if text(item, "text").is_some_and(|t| !t.is_empty()) => {
                    format!("[reasoning] {}", or(item, "text", ""))
                }
                _ => format!("[item:{}]", kind.unwrap_or("unknown")),
            })
        }
        _ => None,
    }
}

/// `formatReadMessage`.
fn format_read(session: &str, page: &Value) -> String {
    if !crate::output::truthy(page.get("ok")) {
        return format!(
            "Session {session} reset: {}",
            page.get("reset")
                .map_or_else(|| "undefined".into(), crate::output::js_string)
        );
    }
    let envelopes = page["envelopes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if envelopes.is_empty() {
        return format!("No events in session {session}");
    }
    let mut turns = std::collections::HashSet::new();
    let lines: Vec<String> = envelopes
        .iter()
        .filter_map(|envelope| {
            let line = format_envelope(envelope)?;
            let turn = envelope["event"]["type"] == "turn";
            (!turn || turns.insert(line.clone())).then_some(line)
        })
        .collect();
    let body = if lines.is_empty() {
        format!("{} event(s) in session {session}", envelopes.len())
    } else {
        lines.join("\n")
    };
    match page
        .get("nextBefore")
        .filter(|b| crate::output::truthy(Some(b)))
    {
        Some(before) => format!("{body}\n\nOlder events: --before '{}'", stringify(before)),
        None => body,
    }
}

pub async fn read(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    // The middleware's login check comes before the command's own.
    let ctx = target::context(env, invocation).await?;
    let before = invocation.string("before").map(before_cursor).transpose()?;
    let scope = target::scope(env, ctx)?;
    let session = invocation.string("session").unwrap_or_default();
    let mut input = Map::new();
    input.insert("workspaceId".into(), json!(invocation.string("workspace")));
    input.insert("sessionId".into(), json!(session));
    let mut input = Value::Object(input);
    limit(invocation, &mut input);
    if let Some(before) = before {
        input["before"] = before;
    }
    let page = call(&scope, invocation, "sessions.read", input).await?;
    Ok(Outcome::Data {
        message: Some(format_read(session, &page)),
        data: Some(page),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_are_checked_and_trimmed() {
        assert_eq!(
            before_cursor(r#"{"epoch":"e","seq":4,"x":1}"#).unwrap(),
            json!({ "epoch": "e", "seq": 4 })
        );
        for bad in [
            "nope",
            r#"{"epoch":"","seq":1}"#,
            r#"{"epoch":"e","seq":-1}"#,
            r#"{"epoch":"e","seq":1.5}"#,
        ] {
            assert_eq!(
                before_cursor(bad).unwrap_err().message,
                "Invalid --before cursor"
            );
        }
    }

    #[test]
    fn pages_read_as_format_read_message_reads_them() {
        let envelope = |event: Value| json!({ "event": event });
        let page = json!({ "ok": true, "nextBefore": { "epoch": "e", "seq": 3 }, "envelopes": [
            envelope(json!({ "type": "session", "session": { "harness": "claude", "status": "idle" } })),
            envelope(json!({ "type": "turn", "turn": { "id": "t1", "status": "done" } })),
            envelope(json!({ "type": "turn", "turn": { "id": "t1", "status": "done" } })),
            envelope(json!({ "type": "item", "item": { "kind": "user_message", "content": [
                { "type": "text", "text": "hi" }, { "type": "image", "name": "a.png" }, { "type": "image" },
            ] } })),
            envelope(json!({ "type": "item", "item": { "kind": "tool_call", "toolName": "Bash" } })),
            envelope(json!({ "type": "item", "item": { "kind": "reasoning", "text": "" } })),
            envelope(json!({ "type": "other" })),
        ] });
        assert_eq!(
            format_read("s1", &page),
            "[session] claude: idle\n[turn t1] done\n[user] hi [attachment: a.png]\n[tool:Bash]  (running)\n[item:reasoning]\n\nOlder events: --before '{\"epoch\":\"e\",\"seq\":3}'"
        );
        assert_eq!(
            format_read("s1", &json!({ "ok": false, "reset": "epoch-changed" })),
            "Session s1 reset: epoch-changed"
        );
        assert_eq!(
            format_read(
                "s1",
                &json!({ "ok": true, "envelopes": [envelope(json!({ "type": "x" }))] })
            ),
            "1 event(s) in session s1"
        );
    }
}
