//! `/terminal/*`: create, dispose and list over REST, and the WebSocket a renderer attaches with
//! (`registerWorkspaceTerminalRoute`). Output goes out as binary frames, untouched; control
//! messages are JSON.

use super::session::{self, Client, Followup, Out, Session};
use super::{CreateOptions, ErrorKind, TerminalError, Terminals, lifecycle};
use axum::Json;
use axum::extract::ws::{self, CloseFrame, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

/// `ws` refuses a close reason over 123 bytes; cut on a character boundary.
pub fn close_reason(message: &str) -> String {
    const MAX: usize = 123;
    if message.len() <= MAX {
        return message.to_owned();
    }
    let mut cut = MAX - 3;
    while !message.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}...", &message[..cut])
}

pub fn theme(value: Option<&str>) -> Option<String> {
    value
        .filter(|v| matches!(*v, "dark" | "light"))
        .map(str::to_owned)
}

pub fn router(terminals: Arc<Terminals>) -> axum::Router {
    axum::Router::new()
        .route("/terminal/sessions", post(create).get(list))
        .route("/terminal/sessions/{terminal_id}", delete(dispose))
        .route("/terminal/resource-sessions", get(resources))
        .route("/terminal/{terminal_id}", get(attach))
        .with_state(terminals)
}

fn text(body: &Value, key: &str) -> Option<String> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

async fn create(State(terminals): State<Arc<Terminals>>, Json(body): Json<Value>) -> Response {
    let (Some(terminal), Some(workspace)) = (text(&body, "terminalId"), text(&body, "workspaceId"))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"Missing terminalId or workspaceId"})),
        )
            .into_response();
    };
    let mut opts = CreateOptions::new(&terminal, &workspace);
    opts.theme_type = theme(body["themeType"].as_str());
    opts.initial_command = text(&body, "initialCommand");
    opts.cwd = text(&body, "cwd");
    opts.cols = body.get("cols").cloned();
    opts.rows = body.get("rows").cloned();
    match terminals.create(opts).await {
        Ok(session) => {
            Json(json!({"terminalId":session.terminal_id,"status":"active"})).into_response()
        }
        // 503: the daemon did not answer now; the same id may be tried again.
        Err(error) => {
            let status = if error.transient {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, Json(json!({"error":error.error}))).into_response()
        }
    }
}

async fn dispose(
    State(terminals): State<Arc<Terminals>>,
    Path(params): Path<HashMap<String, String>>,
) -> Response {
    let terminal = terminal_id(params);
    if terminals.session(&terminal).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error":"Session not found"})),
        )
            .into_response();
    }
    terminals.dispose(&terminal);
    Json(json!({"terminalId":terminal,"status":"disposed"})).into_response()
}

async fn list(
    State(terminals): State<Arc<Terminals>>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    let workspace = query.get("workspaceId").filter(|w| !w.is_empty());
    Json(json!({"sessions":terminals.list(workspace.map(String::as_str), true)}))
}

async fn resources(State(terminals): State<Arc<Terminals>>) -> Json<Value> {
    Json(json!({"sessions":terminals.resource_sessions().await}))
}

async fn attach(
    State(terminals): State<Arc<Terminals>>,
    Path(params): Path<HashMap<String, String>>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let terminal = terminal_id(params);
    let relayed = headers.contains_key(RELAYED_HEADER);
    upgrade.on_upgrade(move |socket| serve(socket, terminals, terminal, query, relayed))
}

/// `ORGANON_RELAYED_HEADER`: the caller came through the relay, not from this machine.
const RELAYED_HEADER: &str = "x-organon-relayed";

/// Under the front door's `/terminal/{*rest}` the outer capture is also in the path parameters.
fn terminal_id(mut params: HashMap<String, String>) -> String {
    params.remove("terminal_id").unwrap_or_default()
}

/// Why an attach failed. `session-gone`: dropped for good, so the renderer drops its scrollback;
/// transient: the renderer keeps trying.
struct AttachError {
    error: String,
    gone: bool,
    transient: bool,
}

impl From<TerminalError> for AttachError {
    fn from(error: TerminalError) -> Self {
        Self {
            transient: error.transient,
            error: error.error,
            gone: false,
        }
    }
}

fn gone(error: String) -> AttachError {
    AttachError {
        error,
        gone: true,
        transient: false,
    }
}

struct AttachRequest {
    terminal: String,
    workspace: Option<String>,
    /// The renderer adds the pane first and lets the attach create the session.
    create: bool,
    theme: Option<String>,
    colors: Option<Value>,
    relayed: bool,
}

impl AttachRequest {
    fn options(&self, workspace: &str) -> CreateOptions {
        let mut opts = CreateOptions::new(&self.terminal, workspace);
        opts.theme_type.clone_from(&self.theme);
        opts.colors.clone_from(&self.colors);
        opts
    }
}

async fn resolve(
    terminals: &Arc<Terminals>,
    request: &AttachRequest,
) -> Result<Arc<Session>, AttachError> {
    let id = request.terminal.as_str();
    let record = terminals.row(id);
    let check = |owner: &str| match &request.workspace {
        Some(requested) => super::wrong_workspace(id, Some(owner), requested)
            .map_or(Ok(()), |e| Err(AttachError::from(e))),
        None => Ok(()),
    };
    if lifecycle::state(record.as_ref()) == lifecycle::State::Disposed {
        return Err(gone(format!("Terminal session \"{id}\" is disposed.")));
    }
    if let Some(existing) = terminals.session(id) {
        // A command session runs anything on this machine: only its own callers reach it.
        if existing.command && request.relayed {
            return Err(AttachError {
                error: COMMAND_RELAYED.to_owned(),
                gone: false,
                transient: false,
            });
        }
        check(&existing.workspace_id)?;
        return Ok(existing);
    }
    let Some(record) = record else {
        // Only an id with no row at all may be created here.
        if request.create
            && let Some(workspace) = &request.workspace
        {
            return Ok(terminals.create(request.options(workspace)).await?);
        }
        return Err(gone(format!(
            "Terminal session \"{id}\" not found; create it before connecting."
        )));
    };
    if lifecycle::state(Some(&record)) == lifecycle::State::Exited {
        return Err(gone(format!("Terminal session \"{id}\" has exited.")));
    }
    let Some(owner) = record.origin_workspace_id.clone() else {
        return Err(AttachError {
            error: format!("Terminal session \"{id}\" is missing a workspace."),
            gone: false,
            transient: false,
        });
    };
    check(&owner)?;
    // The daemon may still own the shell across a host restart: adopt it.
    let mut adopt = request.options(&owner);
    adopt.adopt_only = true;
    match terminals.create(adopt).await {
        Ok(session) => return Ok(session),
        // An unreachable daemon is not a lost shell: let the renderer retry.
        Err(error) if error.kind != ErrorKind::SessionNotActive => return Err(error.into()),
        Err(_) => {}
    }
    // An active row whose shell is gone (sleep, reboot): a new shell under the same id, and the
    // agent that ran there can be resumed.
    println!("[terminal] respawning lost session {id}");
    if let Err(error) =
        terminals.db(|c| super::mark_agent_ended(c, id, "terminal-exited", super::now()))
    {
        eprintln!("[terminal] failed to mark agent binding ended for {id}: {error}");
    }
    let mut respawn = request.options(&owner);
    respawn.restored_notice = true;
    Ok(terminals.create(respawn).await?)
}

pub const COMMAND_RELAYED: &str = "Command sessions are only open to callers on this machine.";

async fn serve(
    socket: WebSocket,
    terminals: Arc<Terminals>,
    terminal: String,
    query: HashMap<String, String>,
    relayed: bool,
) {
    let (client, mut outbox) = Client::new();
    let (mut sink, mut stream) = socket.split();
    let writer = tokio::spawn(async move {
        while let Some(out) = outbox.rx.recv().await {
            let message = match &out {
                Out::Text(text) => ws::Message::Text(text.as_str().into()),
                Out::Binary(bytes) => ws::Message::Binary(bytes.clone().into()),
                Out::Close(code, reason) => ws::Message::Close(Some(CloseFrame {
                    code: *code,
                    reason: reason.as_str().into(),
                })),
                Out::Terminate => break,
            };
            let failed = sink.send(message).await.is_err();
            outbox.sent(&out);
            if failed || matches!(out, Out::Close(..)) {
                break;
            }
        }
    });
    if terminal.is_empty() {
        client.close(1011, "Missing terminalId");
    } else {
        let request = AttachRequest {
            terminal: terminal.clone(),
            workspace: query.get("workspaceId").filter(|w| !w.is_empty()).cloned(),
            create: query.get("create").is_some_and(|c| c == "1"),
            theme: theme(query.get("themeType").map(String::as_str)),
            colors: query
                .get("colors")
                .and_then(|c| serde_json::from_str::<Value>(c).ok())
                .and_then(|c| session::parse_colors(&c)),
            relayed,
        };
        let seq = session::parse_seq(query.get("seq").map(String::as_str));
        let replay = query.get("replay").is_none_or(|r| r != "0");
        let (terminals, client) = (terminals.clone(), client.clone());
        tokio::spawn(async move {
            let resolved = match resolve(&terminals, &request).await {
                Ok(session) => terminals
                    .wait_for_replay(session)
                    .await
                    .map_err(AttachError::from),
                Err(error) => Err(error),
            };
            match resolved {
                Err(error) => {
                    let code = if error.gone {
                        Some("session-gone")
                    } else if error.transient {
                        Some("attach-retryable")
                    } else {
                        None
                    };
                    let mut message = json!({"type":"error","message":error.error});
                    if let Some(code) = code {
                        message["code"] = code.into();
                    }
                    client.send_json(&message);
                    // 1013 "try again later": for log readers; the renderer reads the code.
                    let close = if code == Some("attach-retryable") {
                        1013
                    } else {
                        1011
                    };
                    client.close(close, &close_reason(&error.error));
                }
                Ok(session) => {
                    if client.is_open() && session.attach(&client, &seq, replay) {
                        terminals.record_attach(&request.terminal);
                        terminals.start_sweep();
                    }
                }
            }
        });
    }
    let cut = client.cut.clone();
    loop {
        let next = tokio::select! {
            next = stream.next() => next,
            // Dropping both halves ends the socket, and the backlog with the writer.
            () = cut.notified() => {
                writer.abort();
                break;
            }
        };
        let Some(Ok(message)) = next else { break };
        let text = match message {
            ws::Message::Text(text) => text.to_string(),
            ws::Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            ws::Message::Close(_) => break,
            _ => continue,
        };
        let Some(session) = terminals.session(&terminal) else {
            continue;
        };
        if session.message(&client, &text) == Followup::Dispose {
            terminals.dispose(&terminal);
        }
    }
    client.gone();
    if let Some(session) = terminals.session(&terminal) {
        let attached = session.detach(&client);
        // One mount owns one process: the last client gone ends it.
        if attached && session.command && !session.summary().attached {
            terminals.dispose(&terminal);
        }
    }
    drop(client);
    let _ = writer.await;
}
