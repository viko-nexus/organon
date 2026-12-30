//! `panes` (phase 13, 6-4e-1): pane layout ops for the desktop app over its browser bridge,
//! with each terminal pane's title and agent state from the terminal layer. Answered only with
//! `ORGANON_NEXT_PANES=1` and the layer running. A chat's `newTab` and a `close` that ends a
//! terminal stay the original's, as both reach the chat runtime, unless `ORGANON_NEXT_PANES_CHAT=1`
//! (7-2, D-108): then a Rust chat's `newTab`, and a `close` whose terminal runs no Node chat, are
//! answered here. Input zod would refuse goes to the original too, which refuses it the same way.

use std::sync::LazyLock;

use regex::Regex;
use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};

use super::terminals::layer;
use super::{Answer, Caller, Ctx, input, read_db};
use crate::trpc::{Call, Output, procedure_error};

const DIRECTIONS: [&str; 4] = ["right", "left", "down", "up"];
const AREAS: [&str; 2] = ["main", "sidebar"];
const SIDEBAR_TOOLS: [&str; 4] = ["changes", "file", "files", "browser"];

/// The desktop's bridge: `BROWSER_BRIDGE_URL` and `BROWSER_BRIDGE_SECRET`, both set, the URL one
/// that parses (host-service's `z.string().url()`).
#[derive(Debug, Clone)]
pub struct DesktopBridge {
    pub url: String,
    pub secret: String,
}

impl DesktopBridge {
    pub fn from_env(get: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let url = get("BROWSER_BRIDGE_URL").filter(|v| reqwest::Url::parse(v).is_ok())?;
        let secret = get("BROWSER_BRIDGE_SECRET").filter(|v| !v.is_empty())?;
        Some(Self { url, secret })
    }
}

/// Whether this host answers `path`: the switch is on and the terminal layer runs.
pub(super) fn answers(path: &str, ctx: &Ctx) -> bool {
    path.starts_with("panes.") && ctx.next_panes && ctx.db_path.is_some() && layer(ctx).is_some()
}

fn error(code: &str, message: &str, path: &str) -> Answer {
    let (shape, meta) = procedure_error(code, message, path);
    Answer::Error(shape, meta)
}

/// Reading the input: `Err` when zod would refuse it, so the original refuses it.
type Read<T> = Result<T, ()>;

fn required_string(input: &Map<String, Value>, key: &str, min: usize) -> Read<String> {
    match input.get(key) {
        Some(Value::String(s)) if s.encode_utf16().count() >= min => Ok(s.clone()),
        _ => Err(()),
    }
}

fn optional_string(input: &Map<String, Value>, key: &str, min: usize) -> Read<Option<String>> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(s)) if s.encode_utf16().count() >= min => Ok(Some(s.clone())),
        _ => Err(()),
    }
}

fn optional_bool(input: &Map<String, Value>, key: &str) -> Read<Option<bool>> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        _ => Err(()),
    }
}

fn one_of(input: &Map<String, Value>, key: &str, allowed: &[&str]) -> Read<String> {
    match input.get(key) {
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => Ok(s.clone()),
        _ => Err(()),
    }
}

fn optional_one_of(
    input: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
) -> Read<Option<String>> {
    match input.get(key) {
        None => Ok(None),
        Some(_) => one_of(input, key, allowed).map(Some),
    }
}

/// An op with the optional keys left out when absent, as `JSON.stringify` drops `undefined`.
fn op(kind: &str, fields: Vec<(&str, Option<Value>)>) -> Value {
    let mut map = Map::new();
    map.insert("type".into(), json!(kind));
    for (key, value) in fields {
        if let Some(value) = value {
            map.insert(key.into(), value);
        }
    }
    Value::Object(map)
}

fn some(value: impl Into<Value>) -> Option<Value> {
    Some(value.into())
}

pub(super) async fn run(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Some(input) = input::object(&call) else {
        return Answer::Original;
    };
    let Ok(workspace) = required_string(&input, "workspaceId", 0) else {
        return Answer::Original;
    };
    let path = call.path.clone();
    let name = path.strip_prefix("panes.").unwrap_or_default();
    let pane = || required_string(&input, "paneId", 0);
    let read: Read<Step> = (|| {
        Ok(match name {
            "list" => Step::Apply(op("list", vec![])),
            "split" => {
                let terminal = required_string(&input, "terminalId", 1)?;
                let op = op(
                    "split",
                    vec![
                        ("paneId", some(pane()?)),
                        ("direction", some(one_of(&input, "direction", &DIRECTIONS)?)),
                        ("terminalId", some(terminal.clone())),
                    ],
                );
                Step::Terminal(terminal, op)
            }
            "newTab" => {
                let terminal = optional_string(&input, "terminalId", 1)?;
                let session = optional_string(&input, "sessionId", 1)?;
                let area = optional_one_of(&input, "area", &AREAS)?;
                let focus = optional_bool(&input, "focus")?;
                match (terminal, session) {
                    (Some(_), Some(_)) | (None, None) => Step::Refuse(
                        "BAD_REQUEST",
                        "Pass a terminalId or a sessionId, not both".into(),
                    ),
                    (None, Some(session))
                        if ctx.next_panes_chat
                            && (ctx.next_node_chatless
                                || crate::chat_journal::rust_owned(&session)) =>
                    {
                        Step::Chat(session, area, focus)
                    }
                    (None, Some(_)) => Step::Original,
                    (Some(terminal), None) => {
                        let op = op(
                            "newTab",
                            vec![
                                ("terminalId", some(terminal.clone())),
                                ("area", area.map(Value::from)),
                                ("focus", focus.map(Value::from)),
                            ],
                        );
                        Step::Terminal(terminal, op)
                    }
                }
            }
            "resize" => {
                let ratio = input
                    .get("ratio")
                    .and_then(Value::as_f64)
                    .filter(|r| *r > 0.0 && *r < 1.0)
                    .ok_or(())?;
                Step::Apply(op(
                    "resize",
                    vec![("paneId", some(pane()?)), ("ratio", some(ratio))],
                ))
            }
            "equalize" => Step::Apply(op(
                "equalize",
                vec![(
                    "tabId",
                    optional_string(&input, "tabId", 0)?.map(Value::from),
                )],
            )),
            "focus" => Step::Apply(op("focus", vec![("paneId", some(pane()?))])),
            "close" => Step::Close(
                pane()?,
                optional_bool(&input, "keepTerminal")?.unwrap_or(false),
            ),
            "move" => Step::Apply(op(
                "move",
                vec![
                    ("paneId", some(pane()?)),
                    (
                        "targetPaneId",
                        some(required_string(&input, "targetPaneId", 0)?),
                    ),
                    ("direction", some(one_of(&input, "direction", &DIRECTIONS)?)),
                ],
            )),
            "moveToNewTab" => Step::Apply(op(
                "moveToNewTab",
                vec![
                    ("paneId", some(pane()?)),
                    (
                        "area",
                        optional_one_of(&input, "area", &AREAS)?.map(Value::from),
                    ),
                ],
            )),
            "swap" => Step::Apply(op(
                "swap",
                vec![
                    ("paneId", some(pane()?)),
                    (
                        "withPaneId",
                        some(required_string(&input, "withPaneId", 0)?),
                    ),
                ],
            )),
            "open" => {
                let line = match input.get("line") {
                    None => None,
                    Some(v) => {
                        let n = v.as_f64().ok_or(())?;
                        if n.fract() != 0.0 || n <= 0.0 {
                            return Err(());
                        }
                        Some(v.clone())
                    }
                };
                Step::Open {
                    tool: one_of(&input, "tool", &SIDEBAR_TOOLS)?,
                    url: optional_string(&input, "url", 1)?,
                    path: optional_string(&input, "path", 1)?,
                    line,
                    background: optional_bool(&input, "background")?,
                }
            }
            "sidebar" => {
                let open = match input.get("open") {
                    Some(Value::Bool(b)) => *b,
                    _ => return Err(()),
                };
                Step::Apply(op(
                    "sidebar",
                    vec![
                        ("open", some(open)),
                        (
                            "fullScreen",
                            optional_bool(&input, "fullScreen")?.map(Value::from),
                        ),
                    ],
                ))
            }
            _ => Step::Original,
        })
    })();
    let Ok(step) = read else {
        return Answer::Original;
    };
    match step {
        Step::Original => Answer::Original,
        Step::Refuse(code, message) => error(code, &message, &path),
        Step::Apply(op) => answer(apply(&ctx, &workspace, op).await, &path),
        Step::Terminal(terminal, op) => {
            if let Err(refused) = require_workspace_terminal(&ctx, &workspace, &terminal).await {
                return refused.answer(&path);
            }
            answer(apply(&ctx, &workspace, op).await, &path)
        }
        Step::Chat(session, area, focus) => {
            chat_tab(&ctx, &call, &caller, &workspace, session, area, focus).await
        }
        Step::Close(pane, keep) => close(&ctx, &caller, &workspace, pane, keep, &path).await,
        Step::Open {
            tool,
            url,
            path: target,
            line,
            background,
        } => {
            let target = match target {
                Some(target) if tool == "file" || tool == "changes" => {
                    match worktree_path(&ctx, &workspace).await {
                        Some(Some(root)) if !root.is_empty() => {
                            match resolve_open_path(&tool, &target, &root) {
                                Ok(resolved) => Some(resolved),
                                Err(refused) => return refused.answer(&path),
                            }
                        }
                        Some(_) => Some(target),
                        None => {
                            return error(
                                "INTERNAL_SERVER_ERROR",
                                "the host database is not readable",
                                &path,
                            );
                        }
                    }
                }
                other => other,
            };
            let op = op(
                "open",
                vec![
                    ("tool", some(tool)),
                    ("url", url.map(Value::from)),
                    ("path", target.map(Value::from)),
                    ("line", line),
                    ("background", background.map(Value::from)),
                ],
            );
            answer(apply(&ctx, &workspace, op).await, &path)
        }
    }
}

enum Step {
    Original,
    Refuse(&'static str, String),
    Apply(Value),
    /// An op that names a terminal, which must be this workspace's.
    Terminal(String, Value),
    /// `newTab` of a Rust chat: its session, area and focus.
    Chat(String, Option<String>, Option<bool>),
    Close(String, bool),
    Open {
        tool: String,
        url: Option<String>,
        path: Option<String>,
        line: Option<Value>,
        background: Option<bool>,
    },
}

/// A `TRPCError` the original throws.
struct Refused(&'static str, String);

impl Refused {
    fn answer(self, path: &str) -> Answer {
        error(self.0, &self.1, path)
    }
}

fn answer(result: Result<Value, Refused>, path: &str) -> Answer {
    match result {
        Ok(value) => Answer::Value(Output::json(value)),
        Err(refused) => refused.answer(path),
    }
}

/// `newTab` with `chatTabTarget`, for a chat this host runs. Its terminal is the one this host
/// runs it in, the same one its status report gives host-service's `terminalOfChat`; then this
/// layer's store, which host-service mirrors that to, later.
async fn chat_tab(
    ctx: &Ctx,
    call: &Call,
    caller: &Caller,
    workspace: &str,
    session: String,
    area: Option<String>,
    focus: Option<bool>,
) -> Answer {
    let chat = match super::sessions::require_chat(ctx, call).await {
        Ok(chat) => chat,
        Err(refused) => return refused,
    };
    let (Some(agent), Some(layer)) = (crate::native_chat::preset(&chat.harness), layer(ctx)) else {
        return Answer::Original;
    };
    let running = match &caller.native {
        Some(native) => native.live_terminals().await,
        None => Vec::new(),
    };
    let running = running.into_iter().find(|(id, _)| *id == session);
    let terminal = running.and_then(|(_, terminal)| terminal);
    let terminal = terminal.or_else(|| layer.store.terminal_of_chat(&session));
    // The front door refuses other calls that name a Rust chat's ID, as a terminal too.
    let Some(terminal) = terminal.or_else(crate::js::random_uuid) else {
        return Answer::Original;
    };
    let target = json!({ "sessionId": session, "terminalId": terminal, "agentId": agent });
    let op = op(
        "newTab",
        vec![
            ("chat", some(target)),
            ("area", area.map(Value::from)),
            ("focus", focus.map(Value::from)),
        ],
    );
    answer(apply(ctx, workspace, op).await, &call.path)
}

/// What ending `terminal` needs: the Rust chats on it. `None` when Node runs a chat on it, or this
/// host cannot tell, so the original ends it.
fn ends_here(ctx: &Ctx, caller: &Caller, workspace: &str, terminal: &str) -> Option<Vec<String>> {
    if !ctx.next_panes_chat {
        return None;
    }
    let bound = layer(ctx)?.store.get_chat(terminal);
    ending(
        caller.chats.as_ref(),
        bound,
        caller.native.is_some(),
        workspace,
        terminal,
    )
}

/// [`ends_here`] once its parts are read: the chats that run now on either host, the chat
/// binding of the terminal, and whether this host runs chats.
fn ending(
    live: Option<&crate::chat_reads::LiveSessions>,
    bound: Option<crate::terminal_agents::Binding>,
    native: bool,
    workspace: &str,
    terminal: &str,
) -> Option<Vec<String>> {
    let live = live?;
    let rust = |id: &str| crate::chat_journal::rust_owned(id);
    let node_runs = live
        .iter()
        .any(|(id, on)| !rust(id) && on.as_deref().unwrap_or(id) == terminal);
    if node_runs {
        return None;
    }
    // This host's own record first: the store's copy of it comes later.
    let mut chats: Vec<String> = live
        .iter()
        .filter(|(id, on)| rust(id) && on.as_deref() == Some(terminal))
        .map(|(id, _)| id.clone())
        .collect();
    if chats.is_empty() {
        let bound = bound
            .filter(|b| b.workspace_id == workspace)
            .and_then(|b| b.chat_session_id)
            .filter(|id| rust(id))
            // A binding left from before: that chat runs on another terminal now.
            .filter(|id| !matches!(live.get(id), Some(Some(on)) if on != terminal));
        chats.extend(bound);
    }
    (chats.is_empty() || native).then_some(chats)
}

async fn close(
    ctx: &Ctx,
    caller: &Caller,
    workspace: &str,
    pane: String,
    keep: bool,
    path: &str,
) -> Answer {
    let before = match apply(ctx, workspace, op("list", vec![])).await {
        Ok(before) => before,
        Err(refused) => return refused.answer(path),
    };
    let terminal = layout_tabs(&before)
        .flat_map(|tab| tab["panes"].as_array().into_iter().flatten())
        .find(|p| p["id"].as_str() == Some(pane.as_str()))
        .and_then(|p| p["terminalId"].as_str().filter(|t| !t.is_empty()))
        .map(str::to_owned);
    let ending = match terminal.as_deref().filter(|_| !keep) {
        // Ending the terminal closes its chats, which the chat runtime holds.
        Some(ended) => match ends_here(ctx, caller, workspace, ended) {
            Some(chats) => Some((ended.to_owned(), chats)),
            None => return Answer::Original,
        },
        None => None,
    };
    let closed = apply(
        ctx,
        workspace,
        op(
            "close",
            vec![("paneId", some(pane)), ("keepTerminal", some(keep))],
        ),
    )
    .await;
    match closed {
        Ok(Value::Object(mut result)) => {
            if let Some((ended, chats)) = ending
                && let Some(refused) =
                    end_terminal(ctx, caller, workspace, &ended, chats, path).await
            {
                return refused;
            }
            result.insert(
                "terminalId".into(),
                terminal.map_or(Value::Null, Value::from),
            );
            Answer::Value(Output::json(Value::Object(result)))
        }
        Ok(_) => error("INTERNAL_SERVER_ERROR", "Desktop app sent no layout", path),
        Err(refused) => refused.answer(path),
    }
}

/// The terminal's `killSession`, then `closeChatsOnTerminal` for the Rust chat on it. `Some` is
/// the error the original throws.
async fn end_terminal(
    ctx: &Ctx,
    caller: &Caller,
    workspace: &str,
    terminal: &str,
    chats: Vec<String>,
    path: &str,
) -> Option<Answer> {
    let kill = Call {
        path: path.to_owned(),
        input: Some(json!({ "json": { "workspaceId": workspace, "terminalId": terminal } })),
    };
    match super::terminals::kill_session(ctx.clone(), kill).await {
        Answer::Value(_) => {}
        // Only without the terminal layer, which `answers` already requires for every `panes` call.
        Answer::Original => {
            return Some(error(
                "INTERNAL_SERVER_ERROR",
                "The terminal layer is not running",
                path,
            ));
        }
        refused => return Some(refused),
    }
    let native = caller.native.as_ref()?;
    let mut failed = None;
    for chat in chats {
        let input = json!({ "sessionId": chat, "userClosed": true });
        if let Err(e) = native.command(&chat, "closeSession", &input).await {
            failed.get_or_insert_with(|| error("INTERNAL_SERVER_ERROR", &e.to_string(), path));
        }
    }
    failed
}

/// `allLayoutTabs`: the main area's tabs, then the sidebar's.
fn layout_tabs(result: &Value) -> impl Iterator<Item = &Value> {
    let layout = &result["layout"];
    layout["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(layout["sidebar"]["tabs"].as_array().into_iter().flatten())
}

async fn worktree_path(ctx: &Ctx, workspace: &str) -> Option<Option<String>> {
    let id = workspace.to_owned();
    read_db(ctx, move |c| {
        c.query_row(
            "select worktree_path from workspaces where id = ?1",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(Option::flatten)
    })
    .await
}

/// `requireWorkspaceTerminal`.
async fn require_workspace_terminal(
    ctx: &Ctx,
    workspace: &str,
    terminal: &str,
) -> Result<(), Refused> {
    let id = terminal.to_owned();
    let owner = read_db(ctx, move |c| {
        c.query_row(
            "select origin_workspace_id from terminal_sessions where id = ?1",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
    })
    .await
    .ok_or_else(|| {
        Refused(
            "INTERNAL_SERVER_ERROR",
            "the host database is not readable".into(),
        )
    })?;
    match owner {
        None => Err(Refused(
            "NOT_FOUND",
            format!("No terminal session {terminal} on this host"),
        )),
        Some(Some(owner)) if !owner.is_empty() && owner != workspace => Err(Refused(
            "BAD_REQUEST",
            format!("Terminal {terminal} belongs to another workspace"),
        )),
        Some(_) => Ok(()),
    }
}

/// `applyOp`: the op through the desktop's bridge, then the hosts's details per terminal pane.
async fn apply(ctx: &Ctx, workspace: &str, op: Value) -> Result<Value, Refused> {
    let Some(bridge) = ctx.desktop_bridge.clone() else {
        return Err(Refused(
            "PRECONDITION_FAILED",
            "This host has no pane layout to edit (no desktop app is attached to it).".into(),
        ));
    };
    let id = workspace.to_owned();
    let exists = read_db(ctx, move |c| {
        c.query_row("select 1 from workspaces where id = ?1", [id], |_| Ok(()))
            .optional()
    })
    .await
    .ok_or_else(|| {
        Refused(
            "INTERNAL_SERVER_ERROR",
            "the host database is not readable".into(),
        )
    })?;
    if exists.is_none() {
        return Err(Refused("NOT_FOUND", "Workspace not found".into()));
    }
    // The details are read first: an error after the desktop applied the op would invite a retry.
    let Some(layer) = layer(ctx) else {
        return Err(Refused(
            "SERVICE_UNAVAILABLE",
            "The terminal layer is not running".into(),
        ));
    };
    let titles: std::collections::HashMap<String, Option<String>> = layer
        .terminals
        .list(Some(workspace), true)
        .into_iter()
        .map(|s| (s.terminal_id, s.title))
        .collect();
    let agents: std::collections::HashMap<String, (String, String)> = layer
        .store
        .list_by_workspace(workspace, &Default::default())
        .map_err(|e| Refused("INTERNAL_SERVER_ERROR", e.to_string()))?
        .into_iter()
        .map(|b| (b.terminal_id, (b.agent_id, b.last_event_type)))
        .collect();
    let result = send(&bridge, &json!({ "workspaceId": workspace, "op": op })).await?;
    Ok(add_pane_details(result, &titles, &agents))
}

/// `PaneLayoutBridgeClient.apply`, with `bridgeFetch`'s errors.
async fn send(bridge: &DesktopBridge, body: &Value) -> Result<Value, Refused> {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap_or_default()
    });
    let response = CLIENT
        .post(format!("{}/pane-layout", bridge.url))
        .bearer_auth(&bridge.secret)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        // shortcut: reqwest's message, not undici's ("fetch failed"); same code and prefix.
        .map_err(|e| {
            Refused(
                "INTERNAL_SERVER_ERROR",
                format!("Desktop app unreachable: {e}"),
            )
        })?;
    let status = response.status().as_u16();
    let body: Value = response
        .bytes()
        .await
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| Value::Object(Map::new()));
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let detail = body["error"].as_str().map(str::to_owned);
    if status == 404 && detail.as_deref().is_none_or(str::is_empty) {
        return Err(Refused(
            "PRECONDITION_FAILED",
            "The desktop app on this host is too old to edit pane layouts. Update it and try again."
                .into(),
        ));
    }
    let code = match status {
        400 => "BAD_REQUEST",
        404 => "NOT_FOUND",
        412 | 503 => "PRECONDITION_FAILED",
        504 => "TIMEOUT",
        _ => "INTERNAL_SERVER_ERROR",
    };
    Err(Refused(
        code,
        detail.unwrap_or_else(|| format!("Desktop app error ({status})")),
    ))
}

static LEADING_GLYPHS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^[^\p{L}\p{N}~/.(\[{"'`]+"#).expect("glyph pattern"));

/// `cleanTitle`: an agent's spinner or status glyph in front of its title is noise here.
fn clean_title(title: Option<&str>) -> Option<String> {
    let cleaned = crate::js::trim(&LEADING_GLYPHS.replace(title?, "")).to_owned();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// `agentRunState`.
fn agent_run_state(last_event_type: &str) -> &'static str {
    match last_event_type {
        "Attached" => "starting",
        "Start" => "working",
        "PermissionRequest" => "blocked",
        _ => "idle",
    }
}

/// `addPaneDetails`.
fn add_pane_details(
    mut result: Value,
    titles: &std::collections::HashMap<String, Option<String>>,
    agents: &std::collections::HashMap<String, (String, String)>,
) -> Value {
    let with_details = |tabs: &mut Value| {
        for tab in tabs.as_array_mut().into_iter().flatten() {
            for pane in tab["panes"].as_array_mut().into_iter().flatten() {
                let Some(terminal) = pane["terminalId"]
                    .as_str()
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned)
                else {
                    continue;
                };
                let Some(pane) = pane.as_object_mut() else {
                    continue;
                };
                let title = titles.get(&terminal).and_then(|t| t.as_deref());
                pane.insert(
                    "terminalTitle".into(),
                    clean_title(title).map_or(Value::Null, Value::from),
                );
                pane.insert(
                    "agent".into(),
                    agents.get(&terminal).map_or(
                        Value::Null,
                        |(id, event)| json!({ "id": id, "state": agent_run_state(event) }),
                    ),
                );
            }
        }
    };
    let layout = &mut result["layout"];
    with_details(&mut layout["tabs"]);
    if layout["sidebar"].is_object() {
        with_details(&mut layout["sidebar"]["tabs"]);
    }
    result
}

/// `path.posix.relative` for two absolute paths.
fn relative(from: &str, to: &str) -> String {
    let parts = |p: &str| -> Vec<String> {
        crate::node_path::normalize(p)
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (from, to) = (parts(from), parts(to));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out: Vec<String> = vec!["..".into(); from.len() - common];
    out.extend(to[common..].iter().cloned());
    out.join("/")
}

fn is_inside(root: &str, path: &str) -> bool {
    path == root
        || path.starts_with(&if root.ends_with('/') {
            root.to_owned()
        } else {
            format!("{root}/")
        })
}

fn real(path: &str) -> Option<String> {
    std::fs::canonicalize(path)
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
}

/// `resolveOpenPath`: the editor takes an absolute path and Changes one relative to the
/// worktree; both stay inside it, after symlinks are followed.
fn resolve_open_path(tool: &str, path: &str, worktree: &str) -> Result<String, Refused> {
    let outside = || Refused("BAD_REQUEST", format!("{path} is outside this workspace"));
    if tool == "file" {
        let candidate = if crate::node_path::is_absolute(path) {
            path.to_owned()
        } else {
            crate::node_path::resolve(&[worktree, path]).ok_or_else(outside)?
        };
        let file = real(&candidate).filter(|r| std::path::Path::new(r).is_file());
        let Some(file) = file else {
            return Err(Refused(
                "NOT_FOUND",
                format!("No file {path} in this workspace"),
            ));
        };
        let root = real(worktree).unwrap_or_else(|| worktree.to_owned());
        return if is_inside(&root, &file) {
            Ok(file)
        } else {
            Err(outside())
        };
    }
    let relative_path = crate::node_path::normalize(&if crate::node_path::is_absolute(path) {
        relative(worktree, path)
    } else {
        path.to_owned()
    });
    if relative_path == ".."
        || relative_path.starts_with("../")
        || crate::node_path::is_absolute(&relative_path)
    {
        return Err(outside());
    }
    Ok(relative_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_ends_here_unless_node_may_run_a_chat_on_it() {
        const RUST: &str = "rust:0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c11";
        let live = |pairs: &[(&str, Option<&str>)]| -> crate::chat_reads::LiveSessions {
            pairs
                .iter()
                .map(|(id, on)| (id.to_string(), on.map(str::to_owned)))
                .collect()
        };
        let bound = |workspace: &str, chat: &str| crate::terminal_agents::Binding {
            terminal_id: "t".into(),
            workspace_id: workspace.into(),
            chat_session_id: Some(chat.into()),
            ..Default::default()
        };
        const OTHER: &str = "rust:1b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c11";
        let none = live(&[]);
        let nothing: Option<Vec<String>> = Some(vec![]);
        let chats = |ids: &[&str]| Some(ids.iter().map(|id| id.to_string()).collect::<Vec<_>>());
        assert_eq!(
            ending(None, None, true, "w", "t"),
            None,
            "Node's chats unknown"
        );
        assert_eq!(ending(Some(&none), None, false, "w", "t"), nothing);
        // A Node chat on the terminal, by its terminal or, without one, by its own ID.
        let on_it = live(&[("node", Some("t"))]);
        assert_eq!(ending(Some(&on_it), None, true, "w", "t"), None);
        let is_it = live(&[("t", None)]);
        assert_eq!(ending(Some(&is_it), None, true, "w", "t"), None);
        // A Rust chat that runs on the terminal ends with it, though the store has no copy yet.
        let rust_on_it = live(&[("node", Some("u")), (RUST, Some("t"))]);
        assert_eq!(
            ending(Some(&rust_on_it), None, true, "w", "t"),
            chats(&[RUST])
        );
        let rust = Some(bound("w", RUST));
        assert_eq!(
            ending(Some(&none), rust.clone(), true, "w", "t"),
            chats(&[RUST])
        );
        assert_eq!(
            ending(Some(&none), rust.clone(), false, "w", "t"),
            None,
            "no chat host here"
        );
        // A binding left from before: its chat runs on another terminal now and is not closed.
        let moved = live(&[(RUST, Some("u"))]);
        assert_eq!(ending(Some(&moved), rust.clone(), true, "w", "t"), nothing);
        // The chat that runs on the terminal wins over the binding.
        let newer = live(&[(OTHER, Some("t")), (RUST, Some("u"))]);
        assert_eq!(ending(Some(&newer), rust, true, "w", "t"), chats(&[OTHER]));
        let other = Some(bound("w2", RUST));
        assert_eq!(ending(Some(&none), other, false, "w", "t"), nothing);
        let node = Some(bound("w", "node"));
        assert_eq!(ending(Some(&none), node, false, "w", "t"), nothing);
    }

    #[test]
    fn titles_lose_their_leading_glyphs() {
        assert_eq!(clean_title(Some("◑ Fix login")), Some("Fix login".into()));
        assert_eq!(clean_title(Some("~/src")), Some("~/src".into()));
        assert_eq!(clean_title(Some("  ✳  ")), None);
        assert_eq!(clean_title(None), None);
    }

    #[test]
    fn details_reach_main_and_sidebar_terminal_panes() {
        let result = json!({"paneId": null, "tabId": null, "layout": {
            "tabs": [{"id": "t", "panes": [
                {"id": "a", "terminalId": "term-1"},
                {"id": "b", "terminalId": null},
            ]}],
            "sidebar": {"tabs": [{"id": "s", "panes": [{"id": "c", "terminalId": "term-2"}]}]},
        }});
        let titles = [("term-1".to_owned(), Some("◐ Build".to_owned()))].into();
        let agents = [(
            "term-2".to_owned(),
            ("claude".to_owned(), "PermissionRequest".to_owned()),
        )]
        .into();
        let out = add_pane_details(result, &titles, &agents);
        assert_eq!(
            out["layout"]["tabs"][0]["panes"][0]["terminalTitle"],
            "Build"
        );
        assert_eq!(out["layout"]["tabs"][0]["panes"][0]["agent"], Value::Null);
        assert!(out["layout"]["tabs"][0]["panes"][1].get("agent").is_none());
        let side = &out["layout"]["sidebar"]["tabs"][0]["panes"][0];
        assert_eq!(side["terminalTitle"], Value::Null);
        assert_eq!(side["agent"], json!({"id": "claude", "state": "blocked"}));
    }

    #[test]
    fn open_paths_stay_inside_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let root = root.to_str().unwrap();
        std::fs::write(format!("{root}/a.txt"), "x").unwrap();
        assert_eq!(
            resolve_open_path("file", "a.txt", root).ok(),
            Some(format!("{root}/a.txt"))
        );
        assert_eq!(
            resolve_open_path("file", "missing", root)
                .err()
                .map(|r| r.0),
            Some("NOT_FOUND")
        );
        assert_eq!(
            resolve_open_path("file", "/etc/hosts", root)
                .err()
                .map(|r| r.0),
            Some("BAD_REQUEST")
        );
        assert_eq!(
            resolve_open_path("changes", &format!("{root}/src/x.rs"), root).ok(),
            Some("src/x.rs".into())
        );
        assert_eq!(
            resolve_open_path("changes", "src/../x", root).ok(),
            Some("x".into())
        );
        assert_eq!(
            resolve_open_path("changes", "../x", root)
                .err()
                .map(|r| r.0),
            Some("BAD_REQUEST")
        );
        assert_eq!(
            resolve_open_path("changes", "/elsewhere/x", root)
                .err()
                .map(|r| r.0),
            Some("BAD_REQUEST")
        );
    }

    #[test]
    fn run_states_follow_the_last_event() {
        assert_eq!(agent_run_state("Attached"), "starting");
        assert_eq!(agent_run_state("Start"), "working");
        assert_eq!(agent_run_state("PermissionRequest"), "blocked");
        assert_eq!(agent_run_state("Stop"), "idle");
        assert_eq!(agent_run_state("Failed"), "idle");
    }
}
