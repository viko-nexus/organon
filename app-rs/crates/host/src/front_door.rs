//! The front door: owns the host port and answers host-service's routes and procedures. A call
//! it does not answer is refused; no host-service runs behind it (phase 13 R4).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{self, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite;

use crate::git_watcher::{self, GitWatcher};
use crate::procedures::{self, Answer, Caller, Ctx};
use crate::trpc::{self, Call, ChunkIds};

pub struct FrontDoor {
    client: reqwest::Client,
    ctx: Ctx,
    secret: String,
    allowed_origins: Vec<String>,
    native: std::sync::OnceLock<Arc<crate::native_chat::NativeChat>>,
    git_watcher: Arc<GitWatcher>,
    /// The folders watched for the `fs:` watches of `/events`.
    file_watches: Arc<crate::file_watch::Watches>,
    /// The pull request runtime.
    pull_requests: Option<Arc<crate::pull_request_runtime::Runtime>>,
    /// The workspace naming job (7-10a).
    _naming: Arc<crate::procedures::workspace_naming::Naming>,
    /// The terminal layer, once started (6-4d-4).
    terminals: std::sync::OnceLock<Arc<crate::terminal_layer::TerminalLayer>>,
    /// What is broadcast to every `/events` client, in order.
    events: tokio::sync::broadcast::Sender<ws::Utf8Bytes>,
    rust_calls: AtomicU64,
    /// The tRPC calls refused ([`procedures::refusal`]), and by procedure: what is left to port.
    refused_calls: AtomicU64,
    refused_paths: Mutex<BTreeMap<String, u64>>,
}

impl FrontDoor {
    /// Settles the chats this host runs, before it exits.
    pub async fn stop_chats(&self) {
        if let Some(native) = self.native.get() {
            native.stop_all().await;
        }
    }

    /// Stops the agents of resting chats no pane has shown for this long.
    pub async fn stop_unwatched_chats(&self, after: std::time::Duration) -> usize {
        match self.native.get() {
            Some(native) => native.stop_unwatched(after).await,
            None => 0,
        }
    }

    pub fn new(secret: String, mut ctx: Ctx, allowed_origins: Vec<String>) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        let events = tokio::sync::broadcast::channel(EVENTS_QUEUE).0;
        let mut bridge = crate::bridge::Bridge::new(events.clone(), ctx.db_path.clone());
        if let Some(home) = ctx.home.clone() {
            bridge = bridge.with_session_accounts(home, ctx.usage.clone());
        }
        ctx.bridge = Some(bridge);
        let pull_requests = ctx
            .db_path
            .is_some()
            .then(|| crate::pull_request_runtime::Runtime::system(ctx.clone()));
        if let (Some(runtime), Some(bridge)) = (&pull_requests, &ctx.bridge) {
            bridge.hand_pull_requests_to(runtime);
        }
        let naming = crate::procedures::workspace_naming::Naming::new(ctx.clone(), events.clone());
        if let Some(bridge) = &ctx.bridge {
            bridge.hand_naming_to(&naming);
        }
        let git_watcher = GitWatcher::new(ctx.clone());
        Arc::new(Self {
            client,
            ctx,
            secret,
            allowed_origins,
            native: std::sync::OnceLock::new(),
            git_watcher,
            file_watches: crate::file_watch::Watches::new(),
            pull_requests,
            _naming: naming,
            terminals: std::sync::OnceLock::new(),
            events,
            rust_calls: AtomicU64::new(0),
            refused_calls: AtomicU64::new(0),
            refused_paths: Mutex::default(),
        })
    }

    fn authenticated(&self, headers: &HeaderMap) -> bool {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        token.is_some_and(|t| self.matches_secret(t))
    }

    /// `wsAuth`: the bearer header, or the secret as the `token` query parameter.
    fn ws_authenticated(&self, path_and_query: &str, headers: &HeaderMap) -> bool {
        let token = path_and_query
            .parse::<axum::http::Uri>()
            .ok()
            .and_then(|uri| query_value(&uri, "token"));
        self.authenticated(headers)
            || token.is_some_and(|t| !t.is_empty() && self.matches_secret(&t))
    }

    fn matches_secret(&self, token: &str) -> bool {
        let (a, b) = (self.secret.as_bytes(), token.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }

    /// Hono's `cors()` as host-service configures it: a list of origins.
    fn cors_headers(&self, request: &HeaderMap, response: &mut HeaderMap) {
        let origin = request
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if self.allowed_origins.iter().any(|o| o == origin)
            && let Ok(value) = HeaderValue::from_str(origin)
        {
            response.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
    }

    /// Starts the pull request runtime once the database is migrated ([`Ctx::database_ready`]).
    pub fn start_pull_requests(self: &Arc<Self>) {
        let Some(runtime) = self.pull_requests.clone() else {
            return;
        };
        let ctx = self.ctx.clone();
        let events = self.events.clone();
        tokio::spawn(async move {
            ctx.database_ready().await;
            runtime.start();
            follow_created(events.subscribe(), |id| runtime.created(id)).await;
        });
    }

    /// Starts the terminal layer from `config` once the database the agent store loads is migrated
    /// ([`Ctx::database_ready`]). Until then the terminal calls wait for it.
    pub fn start_terminals(self: &Arc<Self>, config: crate::terminal_layer::Config) {
        let door = self.clone();
        if let Some(bridge) = &self.ctx.bridge {
            bridge.expect_terminals(true);
        }
        tokio::spawn(async move {
            door.ctx.database_ready().await;
            match crate::terminal_layer::TerminalLayer::open(config) {
                Ok(layer) => {
                    layer.start();
                    if let Some(bridge) = &door.ctx.bridge {
                        bridge.hand_terminals_to(&layer);
                    }
                    let _ = door.terminals.set(layer);
                }
                Err(error) => {
                    eprintln!("[front-door] the terminal layer did not start: {error:#}");
                    if let Some(bridge) = &door.ctx.bridge {
                        bridge.expect_terminals(false);
                    }
                }
            }
        });
    }

    /// The six-hourly purge of deleted projects, when this host answers `project.purge`.
    pub fn start_project_purge(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::purge_deleted_projects(self.ctx.clone()));
    }

    /// The attachment store's daily sweep.
    pub fn start_attachment_sweep(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::sweep_attachment_store(self.ctx.clone()));
    }

    /// The project name and Claude context backfills, once.
    pub fn start_boot_backfill(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::boot_backfill(self.ctx.clone()));
    }

    /// Writes and keeps the host manifest for this host's `port`, once its `health.check` answers
    /// (the database is ready).
    pub fn start_host_manifest(self: &Arc<Self>, port: u16) {
        let ctx = &self.ctx;
        let (Some(dir), Some(organization_id)) =
            (ctx.host_manifest_dir(), ctx.organization_id.clone())
        else {
            return;
        };
        let manifest = crate::host_manifest::Manifest {
            pid: std::process::id(),
            endpoint: format!("http://127.0.0.1:{port}"),
            auth_token: self.secret.clone(),
            started_at: crate::effects::now_ms() as i64,
            organization_id,
        };
        let (ctx, client) = (ctx.clone(), self.client.clone());
        tokio::spawn(async move {
            ctx.database_ready().await;
            crate::host_manifest::keep_claimed(dir.into(), manifest, client).await;
        });
    }

    /// Finishes the deletes the previous run was interrupted in, once, when this host answers
    /// `workspaceCleanup.destroy`.
    pub fn start_workspace_reconcile(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(crate::procedures::reconcile_archived_workspaces(
            self.ctx.clone(),
        ))
    }

    /// Provisions the selected agent accounts once, when this host answers the usage writes.
    pub fn start_account_provisioning(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::provision_selected_accounts(
            self.ctx.clone(),
        ));
    }

    /// The terminal layer, waiting for it while it starts.
    pub async fn terminal_layer(&self) -> Option<Arc<crate::terminal_layer::TerminalLayer>> {
        if let Some(layer) = self.terminals.get() {
            return Some(layer.clone());
        }
        self.ctx.bridge.as_ref()?.terminals_ready().await?;
        self.terminals.get().cloned()
    }

    /// The queue and runners this host's parts tell of their writes (git watcher, terminals, chats).
    pub fn bridge(&self) -> Option<crate::bridge::Bridge> {
        self.ctx.bridge.clone()
    }

    pub fn terminal_config(&self) -> Option<crate::terminal_layer::Config> {
        crate::terminal_layer::Config::from_env(&self.ctx, |name| {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        })
    }

    fn count_refused(&self, path: &str) {
        // A caller picks the names, so only this many are kept.
        const MAX_PATHS: usize = 500;
        self.refused_calls.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut paths) = self.refused_paths.lock() {
            if let Some(calls) = paths.get_mut(path) {
                *calls += 1;
            } else if paths.len() < MAX_PATHS && path.len() <= 100 {
                paths.insert(path.to_owned(), 1);
            }
        }
    }
}

pub fn router(door: Arc<FrontDoor>) -> Router {
    Router::new()
        .route("/next/stats", get(stats))
        .route("/terminal/{*rest}", any(terminal_route))
        .route("/browser/{pane}/cdp", any(browser_cdp_route))
        .route("/chat-v3/trpc/{*paths}", any(chat_trpc))
        .route("/trpc/{*paths}", any(trpc_route))
        .fallback(any(fallback))
        .layer(axum::middleware::from_fn_with_state(
            door.clone(),
            cors_here,
        ))
        .with_state(door)
}

/// `allowHeaders` of host-service's `cors()` (app.ts), and Hono's default `allowMethods`.
const CORS_ALLOW_HEADERS: &str =
    "Content-Type,Authorization,trpc-accept,x-organon-client-machine-id,x-organon-user-id";
const CORS_ALLOW_METHODS: &str = "GET,HEAD,PUT,POST,DELETE,PATCH,QUERY";

/// host-service's `cors()`: every preflight answered 204 before any route, and every answer told
/// its allowed origin (7-8c-4).
async fn cors_here(
    State(door): State<Arc<FrontDoor>>,
    request: Request,
    next: axum::middleware::Next,
) -> Response {
    let headers = request.headers().clone();
    let preflight = request.method() == Method::OPTIONS;
    let mut response = if preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    door.cors_headers(&headers, response.headers_mut());
    let out = response.headers_mut();
    out.append(header::VARY, HeaderValue::from_static("Origin"));
    if preflight {
        out.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(CORS_ALLOW_METHODS),
        );
        out.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static(CORS_ALLOW_HEADERS),
        );
        out.append(
            header::VARY,
            HeaderValue::from_static("Access-Control-Request-Headers"),
        );
    }
    response
}

/// Antigravity alone, from the given command (tests). An explicit test key goes only to the ACP
/// child, never through the chat API.
pub fn router_with_native_chat(
    door: Arc<FrontDoor>,
    command: std::path::PathBuf,
    args: Vec<String>,
    gemini_api_key: Option<std::ffi::OsString>,
) -> Router {
    let agent = crate::native_chat::NativeAgent {
        harness: "agy-acp".into(),
        command,
        args,
        translator: None,
    };
    router_with_native_agents(door, vec![agent], gemini_api_key)
}

/// The front door with the chats of the given native agents started and served here, in any
/// registered workspace; every other call is the plain [`router`]'s.
pub fn router_with_native_agents(
    door: Arc<FrontDoor>,
    agents: Vec<crate::native_chat::NativeAgent>,
    gemini_api_key: Option<std::ffi::OsString>,
) -> Router {
    let Some(db) = door.ctx.db_path.clone() else {
        return router(door);
    };
    if agents.is_empty() && !crate::chat_journal::has_rust_chats(&db) {
        return router(door);
    }
    // No Rust chat has an agent at start, so what one left active is settled first.
    if let Err(error) = crate::chat_journal::ChatJournal::open(&db)
        .and_then(|mut journal| journal.settle_stranded(crate::native_chat::now()))
    {
        eprintln!("[chat-journal] could not settle stopped Rust chats: {error:#}");
    }
    let (native, leaving) = crate::native_chat::NativeChat::new(
        db,
        agents,
        gemini_api_key,
        door.ctx.app_home(),
        crate::procedures::attachments::root(&door.ctx),
        door.ctx.bridge.clone(),
        // The pools and the memory review read this host's one quota cache, which also answers
        // `usage.quota`.
        Some(door.ctx.clone()),
    );
    let native = Arc::new(native);
    tokio::spawn(native.clone().purge_daily());
    tokio::spawn(native.clone().stop_unwatched_agents());
    tokio::spawn(native.clone().move_chats(leaving));
    let _ = door.native.set(native.clone());
    if let Some(bridge) = &door.ctx.bridge {
        bridge.hand_native_chat_to(&native);
    }
    Router::new()
        .route("/next/stats", get(stats))
        .route("/terminal/{*rest}", any(terminal_route))
        .route("/browser/{pane}/cdp", any(browser_cdp_route))
        .route("/chat-v3/trpc/{*paths}", any(native_trpc))
        .route("/chat-v3/sessions/{session_id}/stream", get(native_ws))
        .route("/trpc/{*paths}", any(native_host_trpc))
        .route("/next/chats/create", post(native_host_create))
        .route("/next/chats/cut-off", any(native_cut_off))
        .route("/next/chats/cut-off/{answer}", any(native_cut_off))
        .fallback(any(fallback))
        .layer(axum::Extension(native))
        .layer(axum::middleware::from_fn_with_state(
            door.clone(),
            cors_here,
        ))
        .with_state(door)
}

async fn native_trpc(
    State(door): State<Arc<FrontDoor>>,
    axum::Extension(native): axum::Extension<Arc<crate::native_chat::NativeChat>>,
    request: Request,
) -> Response {
    use crate::native_chat::command_id;
    if request.method() != Method::POST || !door.authenticated(request.headers()) {
        return chat_trpc(State(door), request).await;
    }
    let (parts, body) = request.into_parts();
    let raw_name = parts
        .uri
        .path()
        .strip_prefix("/chat-v3/trpc/")
        .unwrap_or_default();
    let name = percent_encoding::percent_decode_str(raw_name).decode_utf8_lossy();
    let batch = trpc::is_batch(parts.uri.query());
    let supported = !parts.headers.contains_key("trpc-accept")
        && parts
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("application/json"))
        && (parts.uri.query() == Some("batch=1") || parts.uri.query().is_none());
    let body = match read_body(body, 2 * 1024 * 1024).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let payload = serde_json::from_slice::<Value>(&body).ok();
    let input = payload
        .as_ref()
        .and_then(|v| if batch { v.get("0") } else { Some(v) });
    let owned = |value: &Value| {
        [
            "sessionId",
            "sourceSessionId",
            "resumeSessionId",
            "continueSessionId",
        ]
        .iter()
        .filter_map(|key| value[*key].as_str())
        .chain(value["resume"]["replacesSessionId"].as_str())
        .any(crate::chat_journal::rust_owned)
    };
    let contains_owned = payload.as_ref().is_some_and(|value| {
        owned(value) || value.as_object().is_some_and(|obj| obj.values().any(owned))
    });
    let calls = name.split(',').count();
    let creates = payload
        .as_ref()
        .map(|payload| {
            name.split(',')
                .enumerate()
                .filter(|(_, procedure)| *procedure == "createSession")
                .filter_map(|(index, _)| {
                    let value = if batch {
                        payload.get(index.to_string())?
                    } else {
                        payload
                    };
                    command_id(value).ok().map(|id| (index, id.to_owned()))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // Receipts take only a lower-case UUID.
    let upper_case_create = payload.as_ref().is_some_and(|payload| {
        name.split(',').enumerate().any(|(index, procedure)| {
            let value = if batch {
                &payload[index.to_string()]
            } else {
                payload
            };
            procedure == "createSession"
                && value["commandId"]
                    .as_str()
                    .is_some_and(|id| id.bytes().any(|b| b.is_ascii_uppercase()))
        })
    });
    // Node runs no chats (D-128): every call naming a chat Node made is answered here, when every
    // call of the request names a chat. Only a close or an Undo runs; the rest find the chat
    // stopped, which its pane opens again here.
    let node_row = |call: &Value| call["sessionId"].is_string();
    let node_rows = supported
        && (batch || calls == 1)
        && payload.as_ref().is_some_and(|payload| {
            (0..calls).all(|index| {
                node_row(if batch {
                    &payload[index.to_string()]
                } else {
                    payload
                })
            })
        });
    let result = if upper_case_create {
        Some(Err(anyhow::anyhow!(
            "A create command ID must be a lower-case UUID"
        )))
    } else if let Some(input) = input
        && supported
        && name == "createSession"
        && let Some(start) = crate::native_chat::Start::parse(input)
        && native.serves(&input["harness"])
    {
        // Ahead of the owned calls below: a resume may name the stopped Rust chat it takes over.
        let resuming = start.resume.is_some();
        match command_id(input) {
            Ok(id) => match native.clone().create(id.to_owned(), start).await {
                Ok(result) => result.map(Ok),
                // The pane shows why its chat did not reopen.
                Err(error)
                    if resuming
                        || error.is::<crate::native_chat::RoomFull>()
                        || error.is::<crate::native_chat::NotStarted>() =>
                {
                    Some(Err(error))
                }
                Err(_) => Some(Err(anyhow::anyhow!(
                    "Native create ownership could not be confirmed"
                ))),
            },
            Err(_) => None,
        }
    } else if contains_owned || node_rows {
        // The desktop's batch link sends calls made together in one request; they run in order.
        // Any batch with a call that names no chat runs nothing.
        let procedures: Vec<&str> = name.split(',').collect();
        let usable = payload
            .as_ref()
            .filter(|_| supported && (batch || procedures.len() == 1));
        let calls: Option<Vec<(&Value, &str)>> = usable.and_then(|payload| {
            (0..procedures.len())
                .map(|index| {
                    let call = if batch {
                        payload.get(index.to_string())?
                    } else {
                        payload
                    };
                    Some((call, call["sessionId"].as_str()?))
                })
                .collect()
        });
        let mut results = Vec::with_capacity(procedures.len());
        match calls {
            Some(calls) => {
                for ((call, id), procedure) in calls.into_iter().zip(&procedures) {
                    let runs = crate::chat_journal::rust_owned(id)
                        || matches!(*procedure, "closeSession" | "undoTurnFiles");
                    results.push(if runs {
                        native.command(id, procedure, call).await
                    } else {
                        Err(node_chat_stopped(&door, id).await)
                    });
                }
            }
            None => results.extend(procedures.iter().map(|_| {
                Err(anyhow::anyhow!(
                    "Unsupported request for a Rust-owned session"
                ))
            })),
        }
        return native_answers(&door, &parts.headers, batch, &procedures, results);
    } else {
        None
    };
    let result = match result {
        Some(result) => result,
        None if creates.is_empty() => {
            return chat_trpc(State(door), Request::from_parts(parts, Body::from(body))).await;
        }
        // A chat this host does not start has nowhere to start: a failed start as Node answers
        // it, which the pane shows instead of retrying.
        None => return no_chat_here(&door, &parts.headers, &name, batch),
    };
    native_answers(&door, &parts.headers, batch, &[&name], vec![result])
}

/// A create of a chat this host does not start: a failed start as Node's router answered it
/// (INTERNAL_SERVER_ERROR), which the pane shows instead of retrying.
fn no_chat_here(door: &FrontDoor, headers: &HeaderMap, name: &str, batch: bool) -> Response {
    let mut answers = name
        .split(',')
        .map(|path| json!({ "error": trpc::internal_error(path, NO_CHAT_HERE) }));
    let body = if batch {
        Value::Array(answers.collect())
    } else {
        answers.next().unwrap_or(Value::Null)
    };
    let mut response = (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(body)).into_response();
    door.cors_headers(headers, response.headers_mut());
    response
}

/// tRPC answers for calls this host ran: a batch answers each call in order, and its status is
/// the calls' shared status, or 207 when they differ, as tRPC's fetch adapter answers.
fn native_answers(
    door: &FrontDoor,
    headers: &HeaderMap,
    batch: bool,
    procedures: &[&str],
    results: Vec<anyhow::Result<Value>>,
) -> Response {
    door.rust_calls
        .fetch_add(results.len() as u64, Ordering::Relaxed);
    let mut statuses = Vec::with_capacity(results.len());
    let answers: Vec<Value> = results
        .into_iter()
        .zip(procedures)
        .map(|(result, path)| match result {
            Ok(value) => {
                statuses.push(StatusCode::OK);
                json!({"result":{"data":value}})
            }
            Err(error) => {
                statuses.push(StatusCode::CONFLICT);
                json!({"error":{"message":error.to_string(),"code":-32009,"data":{"code":"CONFLICT","httpStatus":409,"path":path}}})
            }
        })
        .collect();
    let status = match statuses.split_first() {
        Some((first, rest)) if rest.iter().any(|s| s != first) => StatusCode::MULTI_STATUS,
        Some((first, _)) => *first,
        None => StatusCode::OK,
    };
    let body = if batch {
        Value::Array(answers)
    } else {
        answers.into_iter().next().unwrap_or(Value::Null)
    };
    let mut response = (status, axum::Json(body)).into_response();
    door.cors_headers(headers, response.headers_mut());
    response
}

/// Host procedures that take a Rust-owned chat, answered by their procedures.
const CHAT_PROCEDURES: [&str; 6] = [
    "sessions.create",
    "sessions.get",
    "sessions.read",
    "sessions.resume",
    "skillLearning.save",
    "panes.newTab",
];

/// Host procedures that name a Rust-owned chat run only when they are in `CHAT_PROCEDURES`, or are
/// the CLI's `sessions.send` and `sessions.close`; any other such call is refused.
async fn native_host_trpc(
    State(door): State<Arc<FrontDoor>>,
    axum::Extension(native): axum::Extension<Arc<crate::native_chat::NativeChat>>,
    request: Request,
) -> Response {
    if is_websocket(request.headers()) {
        return trpc_route(State(door), request).await;
    }
    let (parts, body) = request.into_parts();
    let body = match read_body(body, BATCH_BODY_LIMIT).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let paths = parts.uri.path().strip_prefix("/trpc/").unwrap_or_default();
    if !names_rust_session(parts.uri.query().unwrap_or_default(), &body) {
        return trpc_route(State(door), Request::from_parts(parts, Body::from(body))).await;
    }
    let calls = trpc::parse_calls(paths, parts.uri.query(), &body).unwrap_or_default();
    if !calls.is_empty()
        && calls
            .iter()
            .all(|call| CHAT_PROCEDURES.contains(&call.path.as_str()))
    {
        return trpc_route(State(door), Request::from_parts(parts, Body::from(body))).await;
    }
    let plain = parts.method == Method::POST
        && !parts.headers.contains_key("trpc-accept")
        && door.authenticated(&parts.headers);
    let result = match calls.as_slice() {
        [call] if plain => match (call.path.as_str(), call.input_json()) {
            ("sessions.send", Some(input)) => {
                native_sessions_command(&native, "prompt", input).await
            }
            ("sessions.close", Some(input)) => {
                native_sessions_command(&native, "closeSession", input).await
            }
            _ => Err(anyhow::anyhow!(
                "Unsupported request for a Rust-owned session"
            )),
        },
        _ => Err(anyhow::anyhow!(
            "Unsupported request for a Rust-owned session"
        )),
    };
    door.rust_calls.fetch_add(1, Ordering::Relaxed);
    let name = calls.first().map_or("", |c| c.path.as_str());
    let (status, data) = match result {
        Ok(value) => (StatusCode::OK, json!({"result":{"data":{"json":value}}})),
        Err(error) => (
            StatusCode::CONFLICT,
            json!({"error":{"json":{"message":error.to_string(),"code":-32009,"data":{"code":"CONFLICT","httpStatus":409,"path":name}}}}),
        ),
    };
    let batch = trpc::is_batch(parts.uri.query());
    let mut response =
        (status, axum::Json(if batch { json!([data]) } else { data })).into_response();
    door.cors_headers(&parts.headers, response.headers_mut());
    response
}

/// True when the query or the body could carry a Rust-owned session ID, whatever the
/// field name, batch shape, repeated query key or encoding: every decoded query value and the
/// body are searched as text and, when they are JSON, as decoded strings at any depth.
fn names_rust_session(query: &str, body: &[u8]) -> bool {
    fn in_text(text: &str) -> bool {
        text.match_indices("rust:").any(|(at, _)| {
            text.get(at..at + 41)
                .is_some_and(crate::chat_journal::rust_owned)
        })
    }
    fn in_json(value: &Value) -> bool {
        match value {
            Value::String(text) => in_text(text),
            Value::Object(fields) => fields.iter().any(|(k, v)| in_text(k) || in_json(v)),
            Value::Array(items) => items.iter().any(in_json),
            _ => false,
        }
    }
    let found = |text: &str| {
        in_text(text) || serde_json::from_str::<Value>(text).is_ok_and(|v| in_json(&v))
    };
    query
        .split('&')
        .flat_map(|pair| pair.split('='))
        .map(|part| {
            percent_encoding::percent_decode_str(&part.replace('+', " "))
                .decode_utf8_lossy()
                .into_owned()
        })
        .any(|part| found(&part))
        || found(&String::from_utf8_lossy(body))
}

/// Maps the CLI's `sessions.send` and `sessions.close` onto the chat command of the same chat.
pub(crate) async fn native_sessions_command(
    native: &Arc<crate::native_chat::NativeChat>,
    name: &str,
    input: &Value,
) -> anyhow::Result<Value> {
    use anyhow::Context as _;
    let id = input["sessionId"]
        .as_str()
        .filter(|id| crate::chat_journal::rust_owned(id))
        .context("Unsupported request for a Rust-owned session")?;
    anyhow::ensure!(
        input["workspaceId"].as_str().is_some()
            && native.workspace_of(id).await.as_deref() == input["workspaceId"].as_str(),
        "Chat session {id} not found in this workspace"
    );
    let mut id = id.to_owned();
    let command = if name == "prompt" {
        let command_id = match input.get("commandId") {
            Some(id) => id.as_str().context("Invalid command ID")?.to_owned(),
            None => crate::js::random_uuid().context("could not mint command ID")?,
        };
        let text = input["prompt"]
            .as_str()
            .filter(|text| !text.is_empty())
            .context("Invalid prompt text")?;
        id = native.wake(&id).await?;
        json!({
            "sessionId": id,
            "commandId": command_id,
            "clientId": format!("organon-sessions:{command_id}"),
            "content": [{"type":"text","text":text}],
        })
    } else {
        id = native.newest(&id).await?.session_id;
        json!({"sessionId": id, "userClosed": true})
    };
    let mut answer = native.command(&id, name, &command).await?;
    if let Some(answer) = answer.as_object_mut() {
        // A chat whose agent had stopped goes on under a new ID.
        answer.insert("sessionId".into(), json!(id));
    }
    Ok(answer)
}

/// A chat host-service starts for the CLI or an automation, while it still ships (R6 removes
/// both routes). `null`: an agent this host does not run.
async fn native_host_create(
    State(door): State<Arc<FrontDoor>>,
    axum::Extension(native): axum::Extension<Arc<crate::native_chat::NativeChat>>,
    headers: HeaderMap,
    axum::Json(input): axum::Json<Value>,
) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match native.create_for_host(&input, None).await {
        Ok(chat) => axum::Json(chat).into_response(),
        Err(error) => {
            let message = format!("{error:#}");
            (
                StatusCode::CONFLICT,
                axum::Json(json!({"error":{"message":message}})),
            )
                .into_response()
        }
    }
}

/// The chats a restart cut off, for host-service's `sessions.closedMidTurn` and its two answers.
async fn native_cut_off(
    State(door): State<Arc<FrontDoor>>,
    axum::Extension(native): axum::Extension<Arc<crate::native_chat::NativeChat>>,
    answer: Option<Path<String>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let answer = answer.as_ref().map(|Path(answer)| answer.as_str());
    let result = match (method, answer) {
        (Method::GET, None) => native.cut_off().await.map(crate::native_chat::offered),
        (Method::POST, Some("resume")) => native
            .resume_cut_off()
            .await
            .map(|resumed| json!({"resumed":resumed})),
        (Method::POST, Some("keep-paused")) => native
            .keep_cut_off_paused()
            .await
            .map(|()| json!({"ok":true})),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match result {
        Ok(value) => axum::Json(value).into_response(),
        Err(error) => {
            eprintln!("[native-chat] chats cut off by a restart: {error:#}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

async fn native_ws(
    State(door): State<Arc<FrontDoor>>,
    axum::Extension(native): axum::Extension<Arc<crate::native_chat::NativeChat>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    request: Request,
) -> Response {
    use crate::chat_db::{self, PageResult, ReplayResult};
    // Node runs no chats (D-128): its chats' history streams from `chat.db` here too.
    let (mut parts, _) = request.into_parts();
    let Ok(url) = reqwest::Url::parse(&format!("http://localhost{}", parts.uri)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut query = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if query.insert(key, value).is_some() {
            return StatusCode::BAD_REQUEST.into_response();
        }
    }
    if !door.authenticated(&parts.headers)
        && !query
            .get("token")
            .is_some_and(|t| !t.is_empty() && door.matches_secret(t))
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let since = match query.get("since") {
        Some(v) => match chat_db::parse_cursor(v) {
            Some(c) => Some(c),
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
        None => None,
    };
    let text_deltas = query
        .get("deltas")
        .is_some_and(|value| value.split(',').any(|v| v == "text"));
    let mut live = native.subscribe(&id).await;
    let session = id.clone();
    let replay = chat_db::read_chat_db(door.ctx.db_path.as_deref(), move |conn| {
        if let Some(cursor) = since {
            return match chat_db::read_since(conn, &session, &cursor)? {
                ReplayResult::Ok(envelopes) => Ok(Some(envelopes)),
                ReplayResult::Reset => Ok(None),
            };
        }
        match chat_db::read_page(conn, &session, None, 200)? {
            PageResult::Ok { envelopes, .. } => Ok(Some(envelopes)),
            PageResult::Reset => Ok(None),
        }
    })
    .await
    .flatten();
    match WebSocketUpgrade::from_request_parts(&mut parts,&door).await {
        Ok(upgrade)=>upgrade.on_upgrade(move |mut socket|async move {
            let Some(replay)=replay else {
                let _=socket.send(ws::Message::Text(json!({"v":1,"sessionId":id,"ts":crate::native_chat::now(),"reset":{"reason":"journal_missing"}}).to_string().into())).await;
                return;
            };
            let mut high=0;
            for event in replay {
                high=event["cursor"]["seq"].as_u64().unwrap_or(high);
                if socket.send(ws::Message::Text(event.to_string().into())).await.is_err(){return;}
            }
            let Some(ref mut live)=live else {while let Some(Ok(msg))=socket.recv().await {if matches!(msg,ws::Message::Close(_)){return;}}return;};
            loop {
                tokio::select! {
                    message=socket.recv()=>if !matches!(message,Some(Ok(msg)) if !matches!(msg,ws::Message::Close(_))){return;},
                    event=live.recv()=>{
                        let Ok(event)=event else {return;};
                        if let Some(seq)=event["cursor"]["seq"].as_u64(){if seq<=high {continue} high=seq;}
                        else if !text_deltas {continue;}
                        if socket.send(ws::Message::Text(event.to_string().into())).await.is_err(){return;}
                    }
                }
            }
        }),
        Err(e)=>e.into_response(),
    }
}

/// Calls `created` with each new workspace in the clients' queue, until the queue closes. A new
/// worktree is git-idle, so nothing else syncs it before the sweep (host-service's
/// `subscribeToWorkspaceEvents`). Missed ones when it falls behind wait for that sweep.
async fn follow_created(
    mut events: tokio::sync::broadcast::Receiver<ws::Utf8Bytes>,
    created: impl Fn(&str),
) {
    use tokio::sync::broadcast::error::RecvError;
    loop {
        match events.recv().await {
            Ok(text) => {
                if let Some(id) = created_workspace(&text) {
                    created(&id);
                }
            }
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

/// The workspace a `workspace:changed` event with `eventType: "created"` names.
fn created_workspace(text: &str) -> Option<String> {
    if !text.contains("workspace:changed") {
        return None;
    }
    let event: Value = serde_json::from_str(text).ok()?;
    if event["type"] != "workspace:changed" || event["eventType"] != "created" {
        return None;
    }
    event["workspaceId"].as_str().map(str::to_owned)
}

/// How many broadcasts a client may be behind before it is closed; it reconnects and refetches.
const EVENTS_QUEUE: usize = 4096;

/// `/terminal/*` with `wsAuth`: the layer's routes, once it runs.
async fn terminal_route(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    let Some(layer) = door.terminal_layer().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if !door.ws_authenticated(&request.uri().to_string(), request.headers()) {
        return unauthorized();
    }
    door.rust_calls.fetch_add(1, Ordering::Relaxed);
    let headers = request.headers().clone();
    let mut routes = layer.routes.clone();
    let mut response = match tower_service::Service::call(&mut routes, request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    door.cors_headers(&headers, response.headers_mut());
    response
}

fn query_value(uri: &axum::http::Uri, key: &str) -> Option<String> {
    let url = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
    url.query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value.into_owned())
}

/// `wsAuth`'s refusal.
fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({ "error": "Unauthorized" })),
    )
        .into_response()
}

/// `registerBrowserCdpRoute` (7-6b): a CDP client's socket relayed to the desktop bridge's socket
/// for the pane.
async fn browser_cdp_route(
    State(door): State<Arc<FrontDoor>>,
    Path(pane): Path<String>,
    request: Request,
) -> Response {
    if !is_websocket(request.headers()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !door.ws_authenticated(&request.uri().to_string(), request.headers()) {
        return unauthorized();
    }
    let workspace = query_value(request.uri(), "workspaceId").unwrap_or_default();
    let (mut parts, _) = request.into_parts();
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &door).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    door.rust_calls.fetch_add(1, Ordering::Relaxed);
    let bridge = door.ctx.desktop_bridge.clone();
    upgrade
        .max_message_size(CDP_MAX_PAYLOAD)
        .max_frame_size(CDP_MAX_PAYLOAD)
        .on_upgrade(move |client| cdp_relay(client, bridge, pane, workspace))
}

/// `ws`'s default `maxPayload` (100 MiB), for both sockets: a CDP screenshot can pass 16 MiB.
const CDP_MAX_PAYLOAD: usize = 100 << 20;

/// What host-service buffered of a client's frames while the bridge's socket opens.
const CDP_PENDING_FRAMES: usize = 64;
const CDP_PENDING_BYTES: usize = 4 * 1024 * 1024;

async fn cdp_relay(
    mut client: WebSocket,
    bridge: Option<procedures::panes::DesktopBridge>,
    pane: String,
    workspace: String,
) {
    let close = |code: u16, reason: &'static str| {
        ws::Message::Close(Some(ws::CloseFrame {
            code,
            reason: reason.into(),
        }))
    };
    let Some(bridge) = bridge else {
        let _ = client
            .send(close(1011, "No browser bridge on this host"))
            .await;
        return;
    };
    if workspace.is_empty() {
        let _ = client.send(close(1008, "workspaceId is required")).await;
        return;
    }
    let encode = procedures::browser::encode;
    // `url.replace(/^http/, "ws")`.
    let base = match bridge.url.strip_prefix("http") {
        Some(rest) => format!("ws{rest}"),
        None => bridge.url.clone(),
    };
    // Carries the bridge's secret: never logged. tungstenite's handshake trace prints this URL,
    // so trace logging must never be turned on for tungstenite.
    let url = format!(
        "{}/panes/{}/cdp?workspaceId={}&token={}",
        base,
        encode(&pane),
        encode(&workspace),
        encode(&bridge.secret)
    );
    let config = tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(CDP_MAX_PAYLOAD))
        .max_frame_size(None);
    let connecting = tokio_tungstenite::connect_async_with_config(url, Some(config), false);
    tokio::pin!(connecting);
    let (mut pending, mut bytes) = (Vec::new(), 0);
    let mut upstream = loop {
        tokio::select! {
            connected = &mut connecting => match connected {
                Ok((upstream, _)) => break upstream,
                Err(_) => {
                    let _ = client.send(close(1011, "Bridge CDP connection failed")).await;
                    return;
                }
            },
            message = client.recv() => {
                let (message, size) = match message {
                    // `data.length`, in UTF-16 units.
                    Some(Ok(ws::Message::Text(text))) => (
                        tungstenite::Message::text(text.as_str()),
                        text.as_str().encode_utf16().count(),
                    ),
                    Some(Ok(ws::Message::Binary(data))) => {
                        let size = data.len();
                        (tungstenite::Message::binary(data), size)
                    }
                    Some(Ok(ws::Message::Ping(_) | ws::Message::Pong(_))) => continue,
                    // The client left before the bridge answered: its close is answered.
                    Some(Ok(ws::Message::Close(_))) => {
                        // tungstenite queued the reply; closing flushes it.
                        let _ = SinkExt::close(&mut client).await;
                        return;
                    }
                    _ => return,
                };
                // The overflowing frame is counted, as host-service counted it.
                bytes += size;
                if pending.len() >= CDP_PENDING_FRAMES || bytes > CDP_PENDING_BYTES {
                    let _ = client.send(close(1009, "CDP frame backlog exceeded")).await;
                    return;
                }
                pending.push(message);
            }
        }
    };
    for message in pending {
        if upstream.send(message).await.is_err() {
            let _ = client
                .send(close(1011, "Bridge CDP connection failed"))
                .await;
            return;
        }
    }
    pump(client, Some(upstream), Takers::default(), None).await;
}

async fn stats(State(door): State<Arc<FrontDoor>>, headers: HeaderMap) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let rust = door.rust_calls.load(Ordering::Relaxed);
    let refused = door.refused_calls.load(Ordering::Relaxed);
    let total = rust + refused;
    // The names from when host-service answered what this host did not.
    axum::Json(json!({
        "rustCalls": rust,
        "originalCalls": refused,
        "fallbackRate": if total == 0 { 0.0 } else { refused as f64 / total as f64 },
        "originalPaths": door.refused_paths.lock().map(|p| p.clone()).unwrap_or_default(),
    }))
    .into_response()
}

/// How much of a `/trpc/` body this host reads.
const BATCH_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// A request body read up to `limit`.
enum Read {
    Whole(Bytes),
    TooLarge,
}

async fn read_body(body: Body, limit: usize) -> Result<Read, axum::Error> {
    let mut stream = body.into_data_stream();
    let mut chunks: Vec<Bytes> = Vec::new();
    let mut size = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        size += chunk.len();
        if size > limit {
            return Ok(Read::TooLarge);
        }
        chunks.push(chunk);
    }
    Ok(Read::Whole(chunks.concat().into()))
}

/// What one call of a batch needs to answer into the shared stream.
struct Turn {
    door: Arc<FrontDoor>,
    tx: mpsc::UnboundedSender<Bytes>,
    ids: Arc<Mutex<ChunkIds>>,
    caller: Caller,
    authenticated: bool,
}

impl Turn {
    /// Answers one call, and waits until it is written. A call with no procedure here is refused.
    async fn answer(&self, index: usize, mut call: Call, procedure: Option<procedures::Procedure>) {
        procedures::sessions::name_resume(&mut call);
        let path = call.path.clone();
        let answer = match procedure {
            Some(procedure) if procedure.protected && !self.authenticated => {
                // `protectedProcedure`'s refusal (trpc/index.ts).
                let message = "Invalid or missing authentication token.";
                let (shape, meta) = trpc::procedure_error("UNAUTHORIZED", message, &path);
                Answer::Error(shape, meta)
            }
            // A panic in a procedure must still settle its call.
            Some(procedure) => {
                self.door.rust_calls.fetch_add(1, Ordering::Relaxed);
                procedures::settle(&procedure, self.door.ctx.clone(), call, self.caller.clone())
                    .await
            }
            None => Answer::Refused,
        };
        let lines = match answer {
            Answer::Value(output) => match self.ids.lock() {
                Ok(mut ids) => trpc::result_lines(index, &output, &mut ids),
                Err(_) => vec![trpc::error_line(
                    index,
                    &trpc::internal_error(&path, "chunk ids poisoned"),
                    &BTreeMap::new(),
                )],
            },
            Answer::Error(shape, meta) => vec![trpc::error_line(index, &shape, &meta)],
            Answer::Refused => {
                self.door.count_refused(&path);
                let (shape, meta) = procedures::refusal(&path);
                vec![trpc::error_line(index, &shape, &meta)]
            }
        };
        for line in lines {
            let _ = self.tx.send(Bytes::from(line));
        }
    }
}

/// A create this host does not start (7-8c-5).
pub(crate) const NO_CHAT_HERE: &str = "This agent's chats cannot start in this host";
/// A call to a chat Node made, before its pane opened it again here.
const NODE_CHAT_STOPPED: &str = "This chat stopped. Open it again from its pane to go on.";

/// Why a call to a chat that is not this host's runs nothing: a chat Node made is stopped until
/// its pane opens it again here; any other ID names no chat.
async fn node_chat_stopped(door: &FrontDoor, id: &str) -> anyhow::Error {
    let wanted = id.to_owned();
    let row = crate::chat_db::read_chat_db(door.ctx.db_path.as_deref(), move |conn| {
        crate::chat_db::read_session_row(conn, &wanted)
    })
    .await;
    match row {
        Some(None) => anyhow::anyhow!("Chat session {id} not found"),
        _ => anyhow::anyhow!(NODE_CHAT_STOPPED),
    }
}
/// A chat call no host answers: an unknown procedure or an input this host
/// does not read.
const NO_CHAT_CALL_HERE: &str = "This chat call is not answered here";

/// One call of a chat read request; `query` is None for a call `chat.db` does not answer.
struct ChatCall {
    path: String,
    input: Value,
    query: Option<crate::chat_reads::Query>,
}

/// The calls of a plain chat read request, and whether it is a batch.
fn chat_queries(uri: &axum::http::Uri) -> Option<(Vec<ChatCall>, bool)> {
    let paths = uri.path().strip_prefix("/chat-v3/trpc/")?;
    let url = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
    let mut batch = false;
    let mut raw_input = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "batch" if !batch && value == "1" => batch = true,
            "input" if raw_input.is_none() => raw_input = Some(value),
            _ => return None,
        }
    }
    let paths = percent_encoding::percent_decode_str(paths)
        .decode_utf8()
        .ok()?;
    let input: Value = serde_json::from_str(&raw_input?).ok()?;
    let call = |path: &str, input: Value| ChatCall {
        path: path.to_owned(),
        query: crate::chat_reads::Query::parse(path, input.clone()),
        input,
    };
    let calls = if batch {
        paths
            .split(',')
            .enumerate()
            .map(|(index, path)| Some(call(path, input.get(index.to_string())?.clone())))
            .collect::<Option<Vec<_>>>()?
    } else {
        vec![call(&paths, input)]
    };
    Some((calls, batch))
}

async fn chat_trpc(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    let path = request.uri().path();
    if request.method() == Method::POST
        && door.authenticated(request.headers())
        && let Some(name) = path.strip_prefix("/chat-v3/trpc/")
        && name
            .split(',')
            .any(|procedure| procedure == "createSession")
    {
        let batch = trpc::is_batch(request.uri().query());
        return no_chat_here(&door, request.headers(), name, batch);
    }
    if request.method() != Method::GET
        || is_websocket(request.headers())
        || !door.authenticated(request.headers())
        || request.headers().contains_key("trpc-accept")
        || request.headers().contains_key(header::CONTENT_TYPE)
        || request.headers().get(header::ACCEPT).is_some_and(|value| {
            value.as_bytes() == b"application/jsonl" || value.as_bytes() == b"text/event-stream"
        })
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let uri = request.uri().clone();
    let native = request
        .extensions()
        .get::<Arc<crate::native_chat::NativeChat>>()
        .cloned();
    let Some((calls, batch)) = chat_queries(&uri) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let answer = async {
        let mut answers: Vec<Option<Value>> = calls.iter().map(|_| None).collect();
        let (mut here, mut queries, mut elsewhere) = (Vec::new(), Vec::new(), Vec::new());
        for (index, call) in calls.into_iter().enumerate() {
            match call.query {
                Some(query) => {
                    here.push(index);
                    queries.push(query);
                }
                None => elsewhere.push((index, call.path, call.input)),
            }
        }
        // Answered by what git or an agent says, not `chat.db`.
        let (asked, mut elsewhere): (Vec<_>, Vec<_>) =
            elsewhere.into_iter().partition(|(_, path, _)| {
                path == "discoverSessions" || (path == "getTurnChanges" && native.is_some())
            });
        if !here.is_empty() {
            let live = match &native {
                Some(native) => native.live_terminals().await.into_iter().collect(),
                None => crate::chat_reads::LiveSessions::new(),
            };
            let read =
                crate::chat_reads::answer(door.ctx.db_path.as_deref(), queries, live).await?;
            for (index, answer) in here.into_iter().zip(read) {
                door.rust_calls.fetch_add(1, Ordering::Relaxed);
                answers[index] = Some(answer);
            }
        }
        // Last, since each list starts an agent. A chat opens with the changes of all its turns.
        let asked = asked.into_iter().map(|call| {
            let native = native.as_ref();
            async move {
                let answer = match call.1.as_str() {
                    "getTurnChanges" => native?.turn_changes(&call.2).await,
                    _ => Some(match native {
                        Some(native) => native.discover(&call.2).await,
                        // A harness not run here cannot list its history.
                        None => json!({"supported":false,"sessions":[]}),
                    }),
                };
                Some((call, answer))
            }
        });
        let mut asked = futures_util::stream::iter(asked).buffered(4);
        while let Some(answered) = asked.next().await {
            match answered? {
                (call, Some(data)) => {
                    door.rust_calls.fetch_add(1, Ordering::Relaxed);
                    answers[call.0] = Some(json!({"result":{"data":data}}));
                }
                (call, None) => elsewhere.push(call),
            }
        }
        let mut status = StatusCode::OK;
        if !elsewhere.is_empty() {
            status = if elsewhere.len() == answers.len() {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::MULTI_STATUS
            };
            for (index, path, _) in elsewhere {
                answers[index] = Some(json!({"error":{"message":NO_CHAT_CALL_HERE,"code":-32004,
                    "data":{"code":"NOT_FOUND","httpStatus":404,"path":path}}}));
            }
        }
        let answers = answers.into_iter().collect::<Option<Vec<Value>>>()?;
        Some((
            status,
            if batch {
                Value::Array(answers)
            } else {
                answers.into_iter().next()?
            },
        ))
    }
    .await;
    let Some((status, answer)) = answer else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut response = (status, axum::Json(answer)).into_response();
    response.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("trpc-accept, accept, Origin"),
    );
    door.cors_headers(request.headers(), response.headers_mut());
    response
}

async fn trpc_route(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    // No procedure here is a subscription (`ports.subscribe` went in R1).
    if is_websocket(request.headers()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let (parts, body) = request.into_parts();
    let body = match read_body(body, BATCH_BODY_LIMIT).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let batch = trpc::is_batch(parts.uri.query());
    // The CLI and the desktop's main process ask without a stream and get one JSON answer.
    let plain = !parts.headers.contains_key("trpc-accept")
        && parts
            .headers
            .get(header::ACCEPT)
            .is_none_or(|v| v.as_bytes() != b"application/jsonl");
    let wants_stream = batch
        && parts
            .headers
            .get("trpc-accept")
            .is_some_and(|v| v.as_bytes() == b"application/jsonl");
    let calls = parts
        .uri
        .path()
        .strip_prefix("/trpc/")
        .and_then(|paths| trpc::parse_calls(paths, parts.uri.query(), &body).ok());
    // tRPC reads a JSON body only for `application/json`; GET falls back to JSON.
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let json_body = content_type.starts_with("application/json")
        || (parts.method == Method::GET
            && !content_type.starts_with("multipart/form-data")
            && !content_type.starts_with("application/octet-stream"));
    // tRPC answers a streaming request only as a batch, and only by GET or POST; a mutation
    // only by POST.
    let method_ok = parts.method == Method::POST
        || (parts.method == Method::GET
            && calls
                .as_ref()
                .is_some_and(|c| !c.iter().any(|c| procedures::is_mutation(&c.path))));
    let (Some(calls), true, true, true) = (calls, wants_stream || plain, method_ok, json_body)
    else {
        return refused_request(&door, &parts, batch);
    };

    let authenticated = door.authenticated(&parts.headers);
    let mut caller = Caller {
        user_id: parts
            .headers
            .get("x-organon-user-id")
            .and_then(|v| v.to_str().ok())
            .map(|v| crate::js::trim(v).to_owned())
            .filter(|v| !v.is_empty()),
        client_machine_id: parts
            .headers
            .get("x-organon-client-machine-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned),
        chats: None,
        native: None,
        gone: procedures::Gone::default(),
        relayed: parts.headers.contains_key("x-organon-relayed"),
    };
    let answered_here: Vec<Option<procedures::Procedure>> = calls
        .iter()
        .map(|call| procedures::lookup(&call.path, &door.ctx))
        .collect();
    // A batch of mutations: tRPC starts its calls together, and the ones that write without
    // waiting write in the order sent; this host runs them one after another.
    let in_order = calls.len() > 1 && calls.iter().any(|c| procedures::is_mutation(&c.path));
    let reads_chats = calls.iter().zip(&answered_here).any(|(call, here)| {
        let chats = ["sessions.", "skillLearning.", "accountPools."];
        here.is_some()
            && (call.path != "sessions.installedAgents"
                && chats.iter().any(|router| call.path.starts_with(router))
                // The chats on the terminal a pane's close ends, or a chat tab shows (7-2), and
                // the chat an agent run starts or goes on in.
                || matches!(call.path.as_str(), "panes.close" | "panes.newTab" | "agents.run"))
    });
    if reads_chats {
        // Only this host runs chats (D-128).
        caller.native = door.native.get().cloned();
        let mut chats = crate::chat_reads::LiveSessions::new();
        if let Some(native) = &caller.native {
            chats.extend(native.live_terminals().await);
        }
        caller.chats = Some(chats);
    }
    // A create's first chats start in this host's chats (7-13b).
    let creates = calls
        .iter()
        .zip(&answered_here)
        .any(|(call, here)| here.is_some() && call.path.starts_with("workspaces.create"));
    if creates {
        caller.native = door.native.get().cloned();
    }
    let (tx, mut rx) = mpsc::unbounded_channel::<Bytes>();
    // Dropped with the answer stream, when the client has gone.
    let (reader, gone) = tokio::sync::watch::channel(());
    caller.gone = procedures::Gone::watching(gone);
    let ids = Arc::new(Mutex::new(ChunkIds::after_head(calls.len())));
    let _ = tx.send(Bytes::from(trpc::head_line(calls.len())));
    let turn = Arc::new(Turn {
        door: door.clone(),
        tx: tx.clone(),
        ids,
        caller,
        authenticated,
    });
    let calls = calls.into_iter().zip(answered_here).enumerate();
    if in_order {
        let calls: Vec<_> = calls.collect();
        tokio::spawn(async move {
            for (index, (call, procedure)) in calls {
                turn.answer(index, call, procedure).await;
            }
        });
    } else {
        for (index, (call, procedure)) in calls {
            let turn = turn.clone();
            tokio::spawn(async move { turn.answer(index, call, procedure).await });
        }
        // Its sender too: a plain answer is written once every sender is gone.
        drop(turn);
    }
    drop(tx);

    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response_headers.insert(
        header::VARY,
        HeaderValue::from_static("trpc-accept, accept, Origin"),
    );
    door.cors_headers(&parts.headers, &mut response_headers);
    if plain {
        let mut lines = Vec::new();
        while let Some(line) = rx.recv().await {
            lines.extend_from_slice(&line);
        }
        drop(reader);
        return plain_response(&String::from_utf8_lossy(&lines), batch, response_headers);
    }
    let stream = futures_util::stream::unfold((rx, reader), |(mut rx, reader)| async move {
        let bytes = rx.recv().await?;
        Some((Ok::<_, std::convert::Infallible>(bytes), (rx, reader)))
    });
    (response_headers, Body::from_stream(stream)).into_response()
}

/// One JSON answer for the lines of a stream.
fn plain_response(lines: &str, batch: bool, headers: HeaderMap) -> Response {
    match trpc::plain_answer(lines, batch) {
        Ok((status, answer)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            headers,
            axum::Json(answer),
        )
            .into_response(),
        Err(error) => {
            eprintln!("[front-door] could not write a plain answer: {error}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// A `/trpc/` request tRPC would not read as calls (its method, content type or shape): every
/// call it names is refused, in one JSON answer.
fn refused_request(door: &FrontDoor, parts: &axum::http::request::Parts, batch: bool) -> Response {
    let paths = parts.uri.path().strip_prefix("/trpc/").unwrap_or_default();
    let paths = percent_encoding::percent_decode_str(paths).decode_utf8_lossy();
    let paths: Vec<&str> = paths.split(',').collect();
    let mut lines = trpc::head_line(paths.len());
    for (index, path) in paths.iter().enumerate() {
        door.count_refused(path);
        let (shape, meta) = procedures::refusal(path);
        lines.push_str(&trpc::error_line(index, &shape, &meta));
    }
    let mut headers = HeaderMap::new();
    door.cors_headers(&parts.headers, &mut headers);
    plain_response(&lines, batch, headers)
}

fn is_websocket(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

/// `/events`, the one WebSocket route without its own; any other route is not found.
async fn fallback(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    if !is_websocket(request.headers()) || request.uri().path() != "/events" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let path_and_query = request.uri().to_string();
    let (mut parts, _) = request.into_parts();
    if !door.ws_authenticated(&path_and_query, &parts.headers) {
        return unauthorized();
    }
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &door).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    door.rust_calls.fetch_add(1, Ordering::Relaxed);
    let broadcasts = door.events.subscribe();
    let takers = Takers {
        git: Some(git_watcher::Client::new(door.git_watcher.clone())),
        files: Some(crate::file_events::Client::new(
            door.ctx.clone(),
            door.file_watches.clone(),
        )),
    };
    upgrade.on_upgrade(move |client| pump(client, None, takers, Some(broadcasts)))
}

type Broadcasts = tokio::sync::broadcast::Receiver<ws::Utf8Bytes>;

/// What this host answers of an `/events` client's own messages.
#[derive(Default)]
struct Takers {
    git: Option<git_watcher::Client>,
    /// With the frames it has for the client.
    files: Option<(
        crate::file_events::Client,
        tokio::sync::mpsc::UnboundedReceiver<ws::Utf8Bytes>,
    )>,
}

type Upstream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Copies messages both ways, close frames with their code and reason included. When one side
/// closes, the other is closed too. What `takers` take is not passed on, and their frames go to
/// the client. `broadcasts` are sent to the client between the upstream's own messages; a client
/// that falls behind them is closed. Without an upstream, what no taker takes is dropped.
async fn pump(
    client: WebSocket,
    upstream: Option<Upstream>,
    takers: Takers,
    mut broadcasts: Option<Broadcasts>,
) {
    let Takers { mut git, files } = takers;
    let (mut files, mut file_frames) = files.unzip();
    use tokio::sync::broadcast::error::RecvError;
    use tungstenite::protocol::CloseFrame as UpstreamClose;
    let (mut client_tx, mut client_rx) = client.split();
    let direct = upstream.is_none();
    let (mut upstream_tx, mut upstream_rx) = upstream.map(StreamExt::split).unzip();
    // What this host answers itself when there is no original to answer.
    let (refusals, mut refused) = tokio::sync::mpsc::unbounded_channel::<String>();
    let to_upstream = async {
        while let Some(Ok(message)) = client_rx.next().await {
            let (message, closing) = match message {
                ws::Message::Text(text)
                    if git.as_mut().is_some_and(|git| git.takes(&text))
                        || files.as_mut().is_some_and(|files| files.takes(&text)) =>
                {
                    continue;
                }
                ws::Message::Text(text) if direct => {
                    if let Some(refusal) = git.as_ref().and_then(|git| git.refusal(&text)) {
                        let _ = refusals.send(refusal);
                    }
                    continue;
                }
                ws::Message::Text(text) => (tungstenite::Message::text(text.as_str()), false),
                ws::Message::Binary(data) => (tungstenite::Message::binary(data), false),
                ws::Message::Ping(data) => (tungstenite::Message::Ping(data), false),
                ws::Message::Pong(data) => (tungstenite::Message::Pong(data), false),
                ws::Message::Close(frame) => (
                    tungstenite::Message::Close(frame.map(|f| UpstreamClose {
                        code: f.code.into(),
                        reason: f.reason.as_str().into(),
                    })),
                    true,
                ),
            };
            let sent = match upstream_tx.as_mut() {
                Some(upstream_tx) => upstream_tx.send(message).await.is_ok(),
                None => true,
            };
            if !sent || closing {
                break;
            }
        }
        if let Some(mut upstream_tx) = upstream_tx {
            let _ = upstream_tx.close().await;
        }
    };
    let to_client = async {
        loop {
            let broadcast = async {
                match broadcasts.as_mut() {
                    Some(broadcasts) => broadcasts.recv().await,
                    None => std::future::pending().await,
                }
            };
            let file_frame = async {
                match file_frames.as_mut() {
                    Some(frames) => frames.recv().await,
                    None => std::future::pending().await,
                }
            };
            let upstream_message = async {
                match upstream_rx.as_mut() {
                    Some(upstream_rx) => upstream_rx.next().await,
                    None => std::future::pending().await,
                }
            };
            let (message, closing) = tokio::select! {
                Some(text) = file_frame => (ws::Message::Text(text), false),
                Some(text) = refused.recv() => (ws::Message::Text(text.into()), false),
                message = upstream_message => match message {
                    Some(Ok(tungstenite::Message::Text(text))) => {
                        (ws::Message::Text(text.as_str().into()), false)
                    }
                    Some(Ok(tungstenite::Message::Binary(data))) => (ws::Message::Binary(data), false),
                    Some(Ok(tungstenite::Message::Ping(data))) => (ws::Message::Ping(data), false),
                    Some(Ok(tungstenite::Message::Pong(data))) => (ws::Message::Pong(data), false),
                    Some(Ok(tungstenite::Message::Close(frame))) => (
                        ws::Message::Close(frame.map(|f| ws::CloseFrame {
                            code: f.code.into(),
                            reason: f.reason.as_str().into(),
                        })),
                        true,
                    ),
                    Some(Ok(tungstenite::Message::Frame(_))) => continue,
                    _ => break,
                },
                broadcast = broadcast => match broadcast {
                    Ok(text) => (ws::Message::Text(text), false),
                    Err(RecvError::Lagged(_)) => (
                        ws::Message::Close(Some(ws::CloseFrame {
                            code: 1013,
                            reason: "Events fell behind".into(),
                        })),
                        true,
                    ),
                    Err(RecvError::Closed) => break,
                },
            };
            if client_tx.send(message).await.is_err() || closing {
                break;
            }
        }
        let _ = client_tx.close().await;
    };
    tokio::select! {
        () = to_upstream => {}
        () = to_client => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only `workspace:changed` with `created` reaches `created`, and the loop ends with the queue.
    #[tokio::test]
    async fn new_workspaces_in_the_queue_are_synced() {
        let (queue, events) = tokio::sync::broadcast::channel::<ws::Utf8Bytes>(8);
        let seen = std::sync::Mutex::new(Vec::new());
        for event in [
            json!({"type":"workspace:changed","workspaceId":"w1","eventType":"created"}),
            json!({"type":"workspace:changed","workspaceId":"w2","eventType":"updated"}),
            json!({"type":"git:changed","workspaceId":"w3","eventType":"created"}),
            json!({"type":"workspace:changed","eventType":"created"}),
        ] {
            queue.send(event.to_string().into()).unwrap();
        }
        queue.send("workspace:changed, not json".into()).unwrap();
        drop(queue);
        follow_created(events, |id| seen.lock().unwrap().push(id.to_owned())).await;
        assert_eq!(*seen.lock().unwrap(), ["w1"]);
    }
}
