//! `organon sessions` (commands/sessions/, lib/sessions.ts).

use organon_host_client::CliError;
use serde_json::{Map, Value, json};

use super::target::{self, text};
use super::terminals::workspace_options;
use crate::output::{Outcome, stringify, table};
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

const CHAT_AGENT: &str =
    "Chat-capable agent preset id (e.g. `claude`, `codex`) or HostAgentConfig instance UUID";

fn print() -> Opt {
    Opt::boolean("print").desc("Print the deep link URL instead of opening the desktop app")
}

pub fn specs() -> Vec<Cmd> {
    vec![
        workspace_options(Cmd::command("close", "Close (stop) a running chat session")).opt(
            Opt::string("session")
                .required()
                .desc("Chat session ID to close"),
        ),
        workspace_options(Cmd::command(
            "create",
            "Create a chat agent session in an existing workspace",
        ))
        .opt(Opt::string("agent").required().desc(CHAT_AGENT))
        .opt(Opt::string("prompt").desc("Initial prompt sent to the chat session"))
        .opt(
            Opt::string("model")
                .desc("Model for this launch (agent-specific; omit to use the agent default)"),
        )
        .opt(Opt::string("mode").desc(
            "Launch mode for this chat session (agent-specific; omit to use the agent default)",
        ))
        .opt(
            Opt::string("attachment-id")
                .variadic()
                .desc("Pre-uploaded attachment UUID; pass --attachment-id repeatedly"),
        )
        .opt(
            Opt::string("attachment")
                .variadic()
                .desc("Local file path to upload as an attachment to the host. Repeatable"),
        ),
        workspace_options(Cmd::command(
            "import",
            "Adopt a session the agent started outside Organon into a new chat session",
        ))
        .opt(Opt::string("agent").required().desc(CHAT_AGENT))
        .opt(
            Opt::string("native-session")
                .required()
                .desc("The agent's own session ID (e.g. from `claude --resume`)"),
        ),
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
        workspace_options(Cmd::command(
            "open",
            "Open a chat session in the Organon desktop app",
        ))
        .opt(
            Opt::string("session")
                .required()
                .desc("Chat session ID to open"),
        )
        .opt(print()),
        workspace_options(Cmd::command(
            "resume",
            "Resume a stopped chat session in a workspace",
        ))
        .opt(
            Opt::string("session")
                .required()
                .desc("Chat session ID to resume"),
        ),
        workspace_options(Cmd::command(
            "send",
            "Send a follow-up prompt to a chat session, resuming it first if it is stopped",
        ))
        .opt(Opt::string("session").required().desc("Chat session ID"))
        .opt(
            Opt::string("prompt")
                .required()
                .desc("Prompt to send to the chat session"),
        ),
    ]
}

/// `resolveSessionWorkspace`: the workspace's host, its sessions router and `openTab`.
struct Sessions {
    client: organon_host_client::trpc::Client,
    workspace_id: String,
}

impl Sessions {
    async fn resolve(env: &Env, invocation: &Invocation<'_>) -> Result<Self, Failure> {
        let scope = target::resolve(env, invocation).await?;
        let workspace = invocation.string("workspace").unwrap_or_default();
        let (row, host) = scope.workspace(invocation, workspace).await?;
        Ok(Self {
            client: host.client,
            workspace_id: text(&row, "id").unwrap_or(workspace).to_owned(),
        })
    }

    async fn call(&self, mutation: bool, path: &str, input: Value) -> Result<Value, Failure> {
        let result = if mutation {
            self.client.mutation(path, Some(&input), None).await
        } else {
            self.client.query(path, Some(&input), None).await
        };
        Ok(result
            .map_err(|e| call_sessions(e.into()))?
            .unwrap_or(Value::Null))
    }

    /// `openTab`: a background desktop tab for the session; false when no desktop on that host
    /// can show one.
    async fn open_tab(&self, workspace: &str, session_id: &str) -> bool {
        let input = json!({ "workspaceId": workspace, "sessionId": session_id });
        match self
            .client
            .mutation("panes.newTab", Some(&input), None)
            .await
        {
            Ok(_) => true,
            Err(error) => {
                let failure = Failure::from(error);
                let expected = target::code(&failure) == Some("PRECONDITION_FAILED")
                    || target::no_procedure(&failure, "panes.");
                if !expected {
                    eprintln!(
                        "Could not open chat session {session_id} in a desktop tab: {}",
                        target::message(&failure)
                    );
                }
                false
            }
        }
    }
}

/// `desktopTabNote`.
fn tab_note(opened: bool) -> &'static str {
    if opened {
        ", opened in a desktop tab"
    } else {
        ". No desktop tab was opened yet; the Organon desktop app adds one when it shows this workspace"
    }
}

/// `{ ...result, openedInDesktop }`.
fn with_opened(result: Value, opened: bool) -> Value {
    let mut map = result.as_object().cloned().unwrap_or_default();
    map.insert("openedInDesktop".into(), json!(opened));
    Value::Object(map)
}

fn show(result: &Value, key: &str) -> String {
    super::panes::interpolate(result.get(key))
}

/// `URLSearchParams` encoding of a value.
pub(super) fn form_encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                char::from(b).to_string()
            }
            b' ' => "+".into(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// `openUrl`: the desktop app through `open`, not waited on.
pub fn open_url(url: &str) -> Result<(), CliError> {
    let bin = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(bin)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| CliError::new("Failed to open desktop app", Some(&e.to_string())))
}

pub async fn mutate(
    path: &[&str],
    invocation: &Invocation<'_>,
    env: &Env,
) -> Result<Outcome, Failure> {
    let option = |name: &str| invocation.string(name).unwrap_or_default();
    let workspace = option("workspace");
    if path == ["send"] && option("prompt").trim().is_empty() {
        let _ = target::context(env, invocation).await?;
        return Err(CliError::new(
            "Missing --prompt",
            Some("Pass a non-empty --prompt to send to the chat session"),
        )
        .into());
    }
    let sessions = Sessions::resolve(env, invocation).await?;
    let (data, message) = match path {
        ["close"] => {
            let input = json!({ "workspaceId": workspace, "sessionId": option("session") });
            sessions.call(true, "sessions.close", input).await?;
            (
                json!({ "sessionId": option("session"), "closed": true }),
                format!("Closed session {}", option("session")),
            )
        }
        ["create"] => {
            let uploaded = match invocation.strings("attachment") {
                Some(paths) => super::handoff::upload(&sessions.client, &paths).await?,
                None => Vec::new(),
            };
            let mut ids: Vec<String> = invocation
                .strings("attachment-id")
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect();
            ids.extend(uploaded);
            let mut input = json!({ "workspaceId": workspace, "agent": option("agent") });
            for key in ["prompt", "model", "mode"] {
                if let Some(value) = invocation.string(key) {
                    input[key] = json!(value);
                }
            }
            if !ids.is_empty() {
                input["attachmentIds"] = json!(ids);
            }
            let result = sessions.call(true, "sessions.create", input).await?;
            let opened = sessions
                .open_tab(workspace, &show(&result, "sessionId"))
                .await;
            let message = format!(
                "Started {} chat session {} in workspace {workspace}{}",
                show(&result, "label"),
                show(&result, "sessionId"),
                tab_note(opened)
            );
            (with_opened(result, opened), message)
        }
        ["import"] => {
            let native = option("native-session");
            let input = json!({
                "workspaceId": workspace,
                "agent": option("agent"),
                "resumeSessionId": native,
            });
            let result = sessions.call(true, "sessions.create", input).await?;
            let opened = sessions
                .open_tab(workspace, &show(&result, "sessionId"))
                .await;
            let message = format!(
                "Imported {} session {native} as chat session {} in workspace {workspace}{}",
                show(&result, "label"),
                show(&result, "sessionId"),
                tab_note(opened)
            );
            (with_opened(result, opened), message)
        }
        ["open"] => {
            let input = json!({ "workspaceId": workspace, "sessionId": option("session") });
            let found = sessions.call(false, "sessions.get", input).await?;
            let Some(session) =
                target::field(&found, "session").filter(|s| crate::output::truthy(Some(s)))
            else {
                return Err(CliError::new(
                    format!(
                        "Session not found in workspace {workspace}: {}",
                        option("session")
                    ),
                    Some("Run `organon sessions list` to see chat sessions in this workspace"),
                )
                .into());
            };
            let session_id = show(session, "sessionId");
            let url = format!(
                "organon://v2-workspace/{}?sessionId={}",
                sessions.workspace_id,
                form_encode(&session_id)
            );
            let print = invocation.boolean("print").unwrap_or(false);
            if !print {
                open_url(&url)?;
            }
            let message = if print {
                url.clone()
            } else {
                format!("Opening session {session_id} in Organon desktop")
            };
            (
                json!({ "workspaceId": sessions.workspace_id, "sessionId": session.get("sessionId"), "url": url }),
                message,
            )
        }
        ["resume"] => {
            let input = json!({ "workspaceId": workspace, "sessionId": option("session") });
            let result = sessions.call(true, "sessions.resume", input).await?;
            let opened = sessions
                .open_tab(workspace, &show(&result, "sessionId"))
                .await;
            let message = format!(
                "Resumed {} chat session {} in workspace {workspace}{}",
                show(&result, "label"),
                show(&result, "sessionId"),
                tab_note(opened)
            );
            (with_opened(result, opened), message)
        }
        _ => {
            let session = option("session");
            let input = json!({ "workspaceId": workspace, "sessionId": session });
            let resumed = sessions.call(true, "sessions.resume", input).await?;
            let resumed_id = resumed.get("sessionId").cloned().unwrap_or(Value::Null);
            let input = json!({
                "workspaceId": workspace,
                "sessionId": resumed_id,
                "prompt": option("prompt"),
            });
            let result = sessions.call(true, "sessions.send", input).await?;
            let shown = show(&resumed, "sessionId");
            let note = if resumed_id.as_str() == Some(session) {
                String::new()
            } else {
                format!(" (resumed {session} as {shown})")
            };
            let message = if crate::output::truthy(result.get("queued")) {
                format!(
                    "Queued prompt {} for session {shown}{note}",
                    show(&result, "itemId")
                )
            } else {
                format!(
                    "Sent prompt {} to session {shown}{note}",
                    show(&result, "itemId")
                )
            };
            let mut data = result.as_object().cloned().unwrap_or_default();
            data.insert("sessionId".into(), resumed_id);
            (Value::Object(data), message)
        }
    };
    Ok(Outcome::Data {
        data: Some(data),
        message: Some(message),
    })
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
