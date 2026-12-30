//! The front door: owns the host port, answers ported procedures in Rust and hands the rest,
//! HTTP and WebSocket alike, to the original host-service behind it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{self, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::git_watcher::{self, GitWatcher};
use crate::procedures::{self, Answer, Caller, Ctx};
use crate::trpc::{self, Call, ChunkIds, Renumber};

pub struct FrontDoor {
    upstream: String,
    client: reqwest::Client,
    ctx: Ctx,
    secret: String,
    allowed_origins: Vec<String>,
    native: std::sync::OnceLock<Arc<crate::native_chat::NativeChat>>,
    git_watcher: Arc<GitWatcher>,
    /// The folders watched for the `fs:` watches of `/events` (`ORGANON_NEXT_FILE_EVENTS=1`).
    file_watches: Arc<crate::file_watch::Watches>,
    /// The pull request runtime, which host-service does not start behind this host.
    pull_requests: Option<Arc<crate::pull_request_runtime::Runtime>>,
    /// The workspace naming job (`ORGANON_NEXT_NAMING=1` with `ORGANON_NEXT_EVENTS=1`, 7-10a).
    _naming: Option<Arc<crate::procedures::workspace_naming::Naming>>,
    /// The terminal layer, once started (`ORGANON_NEXT_TERMINALS=1`, 6-4d-4).
    terminals: std::sync::OnceLock<Arc<crate::terminal_layer::TerminalLayer>>,
    /// What the original broadcasts to every `/events` client, in order (`ORGANON_NEXT_EVENTS=1`).
    events: tokio::sync::broadcast::Sender<ws::Utf8Bytes>,
    /// The last batch sent per original process (`epoch`), so a retried batch is sent once.
    events_seen: Mutex<std::collections::HashMap<String, u64>>,
    rust_calls: AtomicU64,
    original_calls: AtomicU64,
    /// Plain `health.check`s: the desktop and the CLI asking whether the original itself answers.
    /// They go there by design until host-service retires, so they are not fallbacks.
    probe_calls: AtomicU64,
    /// The original's calls by procedure, to see what is left to move.
    original_paths: Mutex<BTreeMap<String, u64>>,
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

    pub fn new(
        upstream: String,
        secret: String,
        mut ctx: Ctx,
        allowed_origins: Vec<String>,
    ) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();
        let events = tokio::sync::broadcast::channel(EVENTS_QUEUE).0;
        let mut bridge = crate::bridge::Bridge::new(&upstream, secret.clone(), client.clone());
        if ctx.next_destroy_lock {
            bridge = bridge.with_workspace_lock();
        }
        if ctx.next_activity {
            bridge = bridge.with_activity(ctx.db_path.clone());
        }
        if ctx.next_chat_bindings {
            bridge = bridge.with_chat_bindings();
            if ctx.next_session_account
                && let Some(home) = ctx.home.clone()
            {
                bridge = bridge.with_session_accounts(home, ctx.usage.clone());
            }
        }
        if ctx.next_host_only {
            bridge = bridge.host_only();
        }
        if ctx.next_node_chatless {
            bridge = bridge.node_chatless();
        }
        ctx.bridge = Some(if ctx.next_events {
            bridge.with_events(events.clone(), ctx.db_path.clone())
        } else {
            bridge
        });
        let pull_requests = ctx
            .db_path
            .is_some()
            .then(|| crate::pull_request_runtime::Runtime::system(ctx.clone()));
        if let (Some(runtime), Some(bridge)) = (&pull_requests, &ctx.bridge) {
            bridge.hand_pull_requests_to(runtime);
        }
        let naming = (ctx.next_naming && ctx.next_events)
            .then(|| crate::procedures::workspace_naming::Naming::new(ctx.clone(), events.clone()));
        if let (Some(naming), Some(bridge)) = (&naming, &ctx.bridge) {
            bridge.hand_naming_to(naming);
        }
        let git_watcher = GitWatcher::new(ctx.clone());
        Arc::new(Self {
            upstream: upstream.trim_end_matches('/').to_owned(),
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
            events_seen: Mutex::default(),
            rust_calls: AtomicU64::new(0),
            original_calls: AtomicU64::new(0),
            probe_calls: AtomicU64::new(0),
            original_paths: Mutex::default(),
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

    // Node owns startup migrations and recovery of interrupted turns.
    async fn chat_live(&self) -> Option<crate::chat_reads::LiveSessions> {
        // With no original it runs no chats (7-8c-3), nor with Node chatless (7-r4).
        if self.ctx.next_host_only || self.ctx.next_node_chatless {
            return Some(crate::chat_reads::LiveSessions::new());
        }
        crate::bridge::live_chats(&self.client, &self.upstream, &self.secret).await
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
            if ctx.next_pr_created && ctx.next_events {
                follow_created(events.subscribe(), |id| runtime.created(id)).await;
            }
        });
    }

    /// Starts the terminal layer from `config` once the database the agent store loads is migrated
    /// ([`Ctx::database_ready`]). Until then every terminal call goes to the original.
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

    /// The attachment store's daily sweep, with `next_attachment_sweep`.
    pub fn start_attachment_sweep(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::sweep_attachment_store(self.ctx.clone()));
    }

    /// The project name and Claude context backfills, once, with `next_boot_backfill`.
    pub fn start_boot_backfill(self: &Arc<Self>) {
        tokio::spawn(crate::procedures::boot_backfill(self.ctx.clone()));
    }

    /// Writes and keeps the host manifest for this host's `port`, with `next_host_manifest`, once
    /// its `health.check` answers (the database is ready).
    pub fn start_host_manifest(self: &Arc<Self>, port: u16) {
        let ctx = &self.ctx;
        let (true, Some(dir), Some(organization_id)) = (
            ctx.next_host_manifest,
            ctx.host_manifest_dir(),
            ctx.organization_id.clone(),
        ) else {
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
    async fn terminal_layer(&self) -> Option<Arc<crate::terminal_layer::TerminalLayer>> {
        if let Some(layer) = self.terminals.get() {
            return Some(layer.clone());
        }
        self.ctx.bridge.as_ref()?.terminals_ready().await?;
        self.terminals.get().cloned()
    }

    /// The way to the original that this host's parts use (git watcher, terminals, chats).
    pub fn bridge(&self) -> Option<crate::bridge::Bridge> {
        self.ctx.bridge.clone()
    }

    pub fn terminal_config(&self) -> Option<crate::terminal_layer::Config> {
        crate::terminal_layer::Config::from_env(&self.ctx, |name| {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        })
    }

    /// Keeps `health.check`'s version the original's: the desktop waits for it to equal the
    /// version it installed. Every 30 s, or every second while it is unknown.
    pub fn track_original_version(self: &Arc<Self>) {
        if self.upstream.is_empty() {
            return;
        }
        let door = self.clone();
        tokio::spawn(async move {
            loop {
                let known = door.ctx.original_version().is_some();
                if let Some(version) = door.read_original_version().await {
                    door.ctx.set_original_version(version);
                } else {
                    door.ctx.forget_original_version();
                }
                let wait = if known { 30 } else { 1 };
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            }
        });
    }

    /// Counts the calls of a `/trpc/` request the original answers whole.
    fn count_whole(&self, path: &str) {
        if let Some(paths) = path.strip_prefix("/trpc/") {
            paths.split(',').for_each(|path| self.count_original(path));
        }
    }

    fn count_original(&self, path: &str) {
        // A caller picks the names, so only this many are kept.
        const MAX_PATHS: usize = 500;
        self.original_calls.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut paths) = self.original_paths.lock() {
            if let Some(calls) = paths.get_mut(path) {
                *calls += 1;
            } else if paths.len() < MAX_PATHS && path.len() <= 100 {
                paths.insert(path.to_owned(), 1);
            }
        }
    }

    async fn read_original_version(&self) -> Option<String> {
        let text = self
            .client
            .post(format!("{}/trpc/health.check?batch=1", self.upstream))
            .header("trpc-accept", "application/jsonl")
            .header(header::CONTENT_TYPE, "application/json")
            // An original that accepts calls but answers none has no version to vouch for.
            .timeout(std::time::Duration::from_secs(2))
            .body("{}")
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;
        match trpc::decode_stream(&text).ok()?.first()? {
            trpc::Outcome::Result(trpc::Output::Value { json, .. }) => {
                json.get("version")?.as_str().map(str::to_owned)
            }
            _ => None,
        }
    }
}

pub fn router(door: Arc<FrontDoor>) -> Router {
    Router::new()
        .route("/next/stats", get(stats))
        .route("/next/pull-requests/{action}", post(pull_requests_route))
        .route("/next/terminals/{action}", post(terminals_route))
        .route("/next/workspace-lock", post(workspace_lock_route))
        .route("/next/events", post(events_route).layer(EVENTS_BODY_LIMIT))
        .route("/terminal/{*rest}", any(terminal_route))
        .route("/browser/{pane}/cdp", any(browser_cdp_route))
        .route("/chat-v3/trpc/{*paths}", any(chat_trpc))
        .route("/trpc/{*paths}", any(trpc_route))
        .fallback(any(fallback))
        .with_state(door)
}

/// `allowHeaders` of host-service's `cors()` (app.ts), and Hono's default `allowMethods`.
const CORS_ALLOW_HEADERS: &str =
    "Content-Type,Authorization,trpc-accept,x-organon-client-machine-id,x-organon-user-id";
const CORS_ALLOW_METHODS: &str = "GET,HEAD,PUT,POST,DELETE,PATCH,QUERY";

/// With no original (`ORGANON_NEXT_HOST_ONLY=1`, 7-8c-4), host-service's `cors()` here: every
/// preflight answered 204 before any route, and every answer told its allowed origin.
pub fn host_only_cors(app: Router, door: Arc<FrontDoor>) -> Router {
    app.layer(axum::middleware::from_fn_with_state(door, cors_here))
}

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
        gateways: false,
        command,
        args,
        translator: None,
    };
    router_with_native_agents(door, vec![agent], gemini_api_key)
}

/// The front door with new chats for the given native agents (Antigravity, OpenCode) started and
/// served here, in any registered workspace; every other call is the plain [`router`]'s.
pub fn router_with_native_agents(
    door: Arc<FrontDoor>,
    agents: Vec<crate::native_chat::NativeAgent>,
    gemini_api_key: Option<std::ffi::OsString>,
) -> Router {
    router_with_chats(door, agents, Vec::new(), gemini_api_key)
}

/// New chats run here for `agents`. For `resume_only` this host opens only the chats it already
/// owns, which Node cannot run. With neither to serve, chat is all Node's.
pub fn router_with_chats(
    door: Arc<FrontDoor>,
    agents: Vec<crate::native_chat::NativeAgent>,
    resume_only: Vec<crate::native_chat::NativeAgent>,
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
    let (mut native, leaving) = crate::native_chat::NativeChat::new(
        db,
        agents,
        resume_only,
        gemini_api_key,
        door.ctx.app_home(),
        crate::procedures::attachments::root(&door.ctx),
        door.ctx.bridge.clone(),
        // With `ORGANON_NEXT_USAGE=1` the pools and the memory review read this host's one
        // quota cache, which also answers `usage.quota`; otherwise they ask the original.
        door.ctx.next_usage.then(|| door.ctx.clone()),
    );
    native.parallel_start = door.ctx.next_parallel_start;
    native.evict = door.ctx.next_chat_evict;
    native.fork_import_evict = door.ctx.next_fork_import_evict;
    native.no_node_fallback = door.ctx.next_no_node_fallback;
    native.node_chatless = door.ctx.next_node_chatless;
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
        .route("/next/pull-requests/{action}", post(pull_requests_route))
        .route("/next/terminals/{action}", post(terminals_route))
        .route("/next/workspace-lock", post(workspace_lock_route))
        .route("/next/events", post(events_route).layer(EVENTS_BODY_LIMIT))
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
        Ok(Read::TooLarge(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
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
    let create_ids = || creates.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>();
    // Node's schema takes an upper-case UUID, which receipts do not, so such a create would reach
    // Node with no receipt and run again after a Node restart.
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
    // 7-r4: with Node running no chats, every call naming a chat Node made is answered here, when
    // every call of the request names a chat. Only a close or an Undo runs; the rest find the
    // chat stopped, which its pane opens again here.
    let node_row = |call: &Value| door.ctx.next_node_chatless && call["sessionId"].is_string();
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
        && native.serves(&input["harness"], start.resume.is_some())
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
        // Closing tabs of both hosts' chats at once sends each close to its chat's host. Any other
        // batch that also names another chat, or none, runs nothing: no part goes to Node.
        let procedures: Vec<&str> = name.split(',').collect();
        let usable = payload
            .as_ref()
            .filter(|_| supported && (batch || procedures.len() == 1));
        let calls: Option<Vec<(&Value, &str, bool)>> = usable.and_then(|payload| {
            (0..procedures.len())
                .zip(&procedures)
                .map(|(index, procedure)| {
                    let call = if batch {
                        payload.get(index.to_string())?
                    } else {
                        payload
                    };
                    let id = call["sessionId"].as_str()?;
                    let node_close = *procedure == "closeSession" && !owned(call);
                    let here = crate::chat_journal::rust_owned(id) || node_row(call);
                    (here || node_close).then_some((call, id, here))
                })
                .collect()
        });
        let mut results = Vec::with_capacity(procedures.len());
        match calls {
            Some(calls) => {
                for ((call, id, here), procedure) in calls.into_iter().zip(&procedures) {
                    let runs = crate::chat_journal::rust_owned(id)
                        || matches!(*procedure, "closeSession" | "undoTurnFiles");
                    results.push(if here && !runs {
                        Err(anyhow::anyhow!(NODE_CHAT_STOPPED))
                    } else if here {
                        native.command(id, procedure, call).await
                    } else {
                        match &door.ctx.bridge {
                            Some(bridge) => {
                                let path = format!("/chat-v3/trpc/{procedure}");
                                bridge.call(&path, call, NODE_CHAT_CALL).await
                            }
                            None => Err(anyhow::anyhow!(
                                "Unsupported request for a Rust-owned session"
                            )),
                        }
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
    } else if creates.is_empty()
        || door.ctx.next_host_only
        || door.ctx.next_node_chatless
        || native.reserve_node_creates(create_ids()).await.is_ok()
    {
        None
    } else {
        Some(Err(anyhow::anyhow!(
            "Native create ownership could not be confirmed"
        )))
    };
    let result = match result {
        Some(result) => result,
        None if creates.is_empty() => {
            return chat_trpc(State(door), Request::from_parts(parts, Body::from(body))).await;
        }
        // With no original, or Node chatless, a chat this host does not start has nowhere to
        // start: a failed start as Node answers it, which the pane shows instead of retrying.
        None if door.ctx.next_host_only || door.ctx.next_node_chatless => {
            return no_chat_here(&door, &parts.headers, &name, batch);
        }
        None => match native.node_create_answers(create_ids()).await {
            Ok(answers) => match answers.into_iter().flatten().next() {
                None => {
                    // A disconnected caller must not drop the receipt once Node has created the chat.
                    let forward = forward_node_creates(door, native, parts, body, creates, batch);
                    return tokio::spawn(forward)
                        .await
                        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
                }
                Some(chat) if calls == 1 => Ok(json!({"sessionId":chat.id,"epoch":chat.epoch})),
                // shortcut: a batch is not answered in part; split it if a client retries creates in batches.
                Some(_) => Err(anyhow::anyhow!("A retried create must be sent on its own")),
            },
            Err(_) => Err(anyhow::anyhow!(
                "Native create ownership could not be confirmed"
            )),
        },
    };
    native_answers(&door, &parts.headers, batch, &[&name], vec![result])
}

/// tRPC answers for calls this host ran: a batch answers each call in order, and its status is
/// the calls' shared status, or 207 when they differ, as tRPC's fetch adapter answers.
/// A create that only the original could have started, with no original: a failed start as
/// Node's router answers it (INTERNAL_SERVER_ERROR), which the pane shows instead of retrying.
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

/// Node dedupes a create only in memory. The chat it returns goes on the create's receipt, so a
/// retry after a Node restart is answered from there instead of starting a second chat.
async fn forward_node_creates(
    door: Arc<FrontDoor>,
    native: Arc<crate::native_chat::NativeChat>,
    parts: axum::http::request::Parts,
    body: Bytes,
    creates: Vec<(usize, String)>,
    batch: bool,
) -> Response {
    let response = chat_trpc(State(door), Request::from_parts(parts, Body::from(body))).await;
    let (parts, body) = response.into_parts();
    // shortcut: an answer cut off or over 2 MiB keeps no receipt; a POST batch holds only
    // mutations, whose answers are small. Parse the stream if that ever falls back to Node's dedupe.
    let body = match read_body(body, 2 * 1024 * 1024).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge(rest)) => return Response::from_parts(parts, Body::new(rest)),
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };
    if let Ok(answer) = serde_json::from_slice::<Value>(&body) {
        for (index, command_id) in creates {
            let data = &(if batch { &answer[index] } else { &answer })["result"]["data"];
            if let (Some(id), Some(epoch)) = (data["sessionId"].as_str(), data["epoch"].as_str())
                && !crate::chat_journal::rust_owned(id)
            {
                let session = crate::chat_journal::Session {
                    id: id.to_owned(),
                    epoch: epoch.to_owned(),
                };
                // A receipt left without its chat only falls back to Node's own dedupe, as before.
                let _ = native.keep_node_create(command_id, session).await;
            }
        }
    }
    Response::from_parts(parts, Body::from(body))
}

/// A close of Node's chat in a batch that also names a Rust one, same as `native_chat::moves`.
/// shortcut: Node closes in one batch wait one after another, so N closes may take up to N
/// minutes; run them at once if a stuck Node close is ever seen.
const NODE_CHAT_CALL: std::time::Duration = std::time::Duration::from_secs(60);

/// Host procedures that take a Rust-owned chat: answered here, or in host-service, which reads the
/// `chat.db` both hosts share and comes back here to start, resume or prompt the chat.
const NODE_TAKES: [&str; 6] = [
    "sessions.create",
    "sessions.get",
    "sessions.read",
    "sessions.resume",
    "skillLearning.save",
    "panes.newTab",
];

/// Host procedures that name a Rust-owned chat reach Node only when they are in `NODE_TAKES`. The
/// CLI's `sessions.send` and `sessions.close` run in Rust; any other such call is refused. The only host
/// subscription (`ports`) takes no chat, so WebSockets on this path go to the original as before.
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
        // Too large to check for a Rust-owned chat, so it does not reach Node either.
        Ok(Read::TooLarge(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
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
            .all(|call| NODE_TAKES.contains(&call.path.as_str()))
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

/// True when the query or the body could carry a Rust-owned session ID to Node, whatever the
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
async fn native_sessions_command(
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

/// A chat host-service starts itself, for the CLI or an automation. `null` leaves it to Node.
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
    // 7-r4: with Node running no chats, its chats' history streams from `chat.db` here too.
    if !crate::chat_journal::rust_owned(&id) && !door.ctx.next_node_chatless {
        return fallback(State(door), request).await;
    }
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

/// host-service's own callers: `refresh` after a pull request write, which waits, and `created`
/// for a workspace it made. 404 when this host runs no runtime.
async fn pull_requests_route(
    State(door): State<Arc<FrontDoor>>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(runtime) = door.pull_requests.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let input: Value = serde_json::from_slice(&body).unwrap_or_default();
    let ids: Option<Vec<String>> = input
        .get("workspaceIds")
        .and_then(Value::as_array)
        .and_then(|ids| {
            ids.iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect()
        });
    match (action.as_str(), ids) {
        ("refresh", Some(ids)) => runtime.refresh_by_workspaces(ids).await,
        ("created", Some(ids)) => ids.iter().for_each(|id| runtime.created(id)),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    }
    axum::Json(json!({ "ok": true })).into_response()
}

/// `/next/workspace-lock`: the delete and restore guard for the original's own deletes and
/// restores, when this host holds it (7-12). The body and answer are those of the original's
/// `/front-door/workspace-delete` claim, check and release.
async fn workspace_lock_route(
    State(door): State<Arc<FrontDoor>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    use crate::bridge::WorkspaceBusy;
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(lock) = door.ctx.bridge.as_ref().and_then(|b| b.workspace_lock()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let input: Value = serde_json::from_slice(&body).unwrap_or_default();
    let text = |key: &str| {
        input
            .get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    };
    let (Some(action), Some(workspace_id), Some(claim)) =
        (text("action"), text("workspaceId"), text("claim"))
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let data = match action {
        "claim" => {
            let kind = match input.get("kind") {
                None => WorkspaceBusy::Delete,
                Some(kind) => match serde_json::from_value(kind.clone()) {
                    Ok(kind) => kind,
                    Err(_) => return StatusCode::BAD_REQUEST.into_response(),
                },
            };
            match lock.claim(workspace_id, claim, kind) {
                Ok(()) => json!({ "claimed": true }),
                Err(busy) => json!({ "claimed": false, "busy": busy }),
            }
        }
        "check" => json!({ "held": lock.holds(workspace_id, claim) }),
        "release" => json!({ "released": lock.release(workspace_id, claim) }),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    axum::Json(json!({ "result": { "data": data } })).into_response()
}

/// `/next/terminals/{action}`: the terminal layer for the original's own callers (6-4d-4b-2).
async fn terminals_route(
    State(door): State<Arc<FrontDoor>>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(layer) = door.terminal_layer().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(input) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({ "error": "Invalid body" })),
        )
            .into_response();
    };
    match crate::terminal_api::handle(&layer, &action, input).await {
        None => StatusCode::NOT_FOUND.into_response(),
        Some(Err(crate::terminal_api::BadInput(error))) => (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({ "error": error })),
        )
            .into_response(),
        Some(Ok(answer)) => axum::Json(answer).into_response(),
    }
}

/// Node keeps a batch under 1 MB; a single larger event is sent alone.
const EVENTS_BODY_LIMIT: axum::extract::DefaultBodyLimit =
    axum::extract::DefaultBodyLimit::max(8 << 20);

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

/// `/next/events`: the original's broadcasts, in order, for every `/events` client (6-4e-5a).
async fn events_route(
    State(door): State<Arc<FrontDoor>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !door.authenticated(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !door.ctx.next_events {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(mut body) = serde_json::from_slice::<Value>(&body) else {
        return bad_events();
    };
    let (Some(epoch), Some(seq)) = (
        body.get("epoch").and_then(Value::as_str).map(str::to_owned),
        body.get("seq").and_then(Value::as_u64),
    ) else {
        return bad_events();
    };
    let Some(Value::Array(events)) = body.get_mut("events").map(Value::take) else {
        return bad_events();
    };
    // Held while sending: a retry that overlaps its timed-out first try is sent once, in order.
    let mut seen = door
        .events_seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if seen.get(&epoch).is_some_and(|&last| seq <= last) {
        return axum::Json(json!({ "ok": true, "duplicate": true })).into_response();
    }
    seen.insert(epoch, seq);
    for event in &events {
        // No client connected is not a failure: the original drops the event too.
        let _ = door.events.send(event.to_string().into());
    }
    drop(seen);
    axum::Json(json!({ "ok": true })).into_response()
}

fn bad_events() -> Response {
    (
        StatusCode::BAD_REQUEST,
        axum::Json(json!({ "error": "Invalid body" })),
    )
        .into_response()
}

/// `/terminal/*` with `wsAuth`: the layer's routes once it runs, else the original's.
async fn terminal_route(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    let Some(layer) = door.terminal_layer().await else {
        return fallback(State(door), request).await;
    };
    // The original answers a CORS preflight for every route.
    if request.method() == Method::OPTIONS {
        return fallback(State(door), request).await;
    }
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

/// `registerBrowserCdpRoute` with `ORGANON_NEXT_BROWSER=1` (7-6b): a CDP client's socket relayed to
/// the desktop bridge's socket for the pane. Anything else goes to the original.
async fn browser_cdp_route(
    State(door): State<Arc<FrontDoor>>,
    Path(pane): Path<String>,
    request: Request,
) -> Response {
    if !door.ctx.next_browser
        || request.method() == Method::OPTIONS
        || !is_websocket(request.headers())
    {
        return fallback(State(door), request).await;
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

/// What the original buffers of a client's frames while the bridge's socket opens.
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
                // The overflowing frame is counted, as the original counts it.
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
    let original = door.original_calls.load(Ordering::Relaxed);
    let total = rust + original;
    axum::Json(json!({
        "rustCalls": rust,
        "originalCalls": original,
        "probeCalls": door.probe_calls.load(Ordering::Relaxed),
        "fallbackRate": if total == 0 { 0.0 } else { original as f64 / total as f64 },
        "originalPaths": door.original_paths.lock().map(|p| p.clone()).unwrap_or_default(),
        "migrationFailed": door.ctx.migration_failed(),
    }))
    .into_response()
}

const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn forwardable(name: &HeaderName) -> bool {
    name != header::HOST && name != header::CONTENT_LENGTH && !HOP_BY_HOP.contains(&name.as_str())
}

/// How much of a `/trpc/` body Rust reads to split a batch. The original has no limit, so a
/// larger body goes to it as it arrives.
const BATCH_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// A request body read up to `limit`, or the whole body again, as a stream, when it is larger.
enum Read {
    Whole(Bytes),
    TooLarge(reqwest::Body),
}

async fn read_body(body: Body, limit: usize) -> Result<Read, axum::Error> {
    let mut stream = body.into_data_stream();
    let mut chunks: Vec<Bytes> = Vec::new();
    let mut size = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        size += chunk.len();
        chunks.push(chunk);
        if size > limit {
            let read = futures_util::stream::iter(chunks.into_iter().map(Ok::<_, axum::Error>));
            return Ok(Read::TooLarge(reqwest::Body::wrap_stream(
                read.chain(stream),
            )));
        }
    }
    Ok(Read::Whole(chunks.concat().into()))
}

/// What one call of a batch needs to answer into the shared stream.
struct Turn {
    door: Arc<FrontDoor>,
    tx: mpsc::UnboundedSender<Bytes>,
    ids: Arc<Mutex<ChunkIds>>,
    headers: HeaderMap,
    caller: Caller,
}

impl Turn {
    /// Answers one call in Rust, or hands it to the original, and waits until it is written.
    async fn answer(&self, index: usize, mut call: Call, procedure: procedures::Procedure) {
        procedures::sessions::name_resume(&mut call);
        let path = call.path.clone();
        // A panic in a procedure must still settle its call.
        let answer = procedures::settle(
            &procedure,
            self.door.ctx.clone(),
            call.clone(),
            self.caller.clone(),
        )
        .await;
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
            Answer::Original => {
                self.door.rust_calls.fetch_sub(1, Ordering::Relaxed);
                self.door.count_original(&path);
                forward_calls(
                    &self.door,
                    &self.headers,
                    vec![(index, call)],
                    &self.tx,
                    &self.ids,
                )
                .await;
                return;
            }
        };
        for line in lines {
            let _ = self.tx.send(Bytes::from(line));
        }
    }
}

/// With no original (`ORGANON_NEXT_HOST_ONLY=1`, 7-8c-4), what only it answers.
pub(crate) const NO_ORIGINAL: &str = "no original host-service runs";
/// A create with no original that this host does not start (7-8c-5).
pub(crate) const NO_CHAT_HERE: &str = "This agent's chats cannot start in this host";
/// A call to a chat Node made, with Node chatless, before its pane opened it again here.
const NODE_CHAT_STOPPED: &str = "This chat stopped. Open it again to go on.";
/// A chat call no host answers, with Node chatless: an unknown procedure or an input this host
/// does not read.
const NO_CHAT_CALL_HERE: &str = "This chat call is not answered here";

fn no_original() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, NO_ORIGINAL).into_response()
}

/// The original's address: none with `host_only`, which refuses one, else the one given.
pub fn upstream_for(host_only: bool, upstream: Option<String>) -> anyhow::Result<String> {
    match (host_only, upstream) {
        (true, Some(_)) => anyhow::bail!(
            "ORGANON_NEXT_HOST_ONLY is set together with ORGANON_NEXT_UPSTREAM: not starting"
        ),
        (true, None) => Ok(String::new()),
        (false, Some(upstream)) => Ok(upstream),
        (false, None) => anyhow::bail!("ORGANON_NEXT_UPSTREAM is required"),
    }
}

async fn proxy_http(
    door: &FrontDoor,
    method: Method,
    path_and_query: &str,
    headers: &HeaderMap,
    body: impl Into<reqwest::Body>,
) -> Response {
    if door.upstream.is_empty() {
        return no_original();
    }
    let url = format!("{}{}", door.upstream, path_and_query);
    let mut request = door.client.request(method, url).body(body);
    for (name, value) in headers.iter().filter(|(n, _)| forwardable(n)) {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(upstream) => {
            let mut response = Response::builder().status(upstream.status());
            for (name, value) in upstream
                .headers()
                .iter()
                .filter(|(n, _)| !HOP_BY_HOP.contains(&n.as_str()))
            {
                response = response.header(name, value);
            }
            response
                .body(Body::from_stream(upstream.bytes_stream()))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            format!("original host-service: {error}"),
        )
            .into_response(),
    }
}

/// One call of a chat read request; `query` is None for a call only Node answers.
struct ChatCall {
    path: String,
    input: Value,
    query: Option<crate::chat_reads::Query>,
}

/// The calls of a plain chat read request, and whether it is a batch.
fn chat_queries(uri: &axum::http::Uri, node_chatless: bool) -> Option<(Vec<ChatCall>, bool)> {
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
        query: crate::chat_reads::Query::parse(path, input.clone(), node_chatless),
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

/// Node's answers for its own calls of a batch this host answers in part.
async fn node_chat_answers(
    door: &FrontDoor,
    headers: &HeaderMap,
    calls: &[(usize, String, Value)],
) -> Option<(StatusCode, Vec<Value>)> {
    let paths: Vec<&str> = calls.iter().map(|(_, path, _)| path.as_str()).collect();
    let input: serde_json::Map<String, Value> = calls
        .iter()
        .enumerate()
        .map(|(index, (.., input))| (index.to_string(), input.clone()))
        .collect();
    let mut url = reqwest::Url::parse(&format!(
        "http://localhost/chat-v3/trpc/{}",
        paths.join(",")
    ))
    .ok()?;
    url.query_pairs_mut()
        .append_pair("batch", "1")
        .append_pair("input", &Value::Object(input).to_string());
    let path = format!("{}?{}", url.path(), url.query()?);
    let response = proxy_http(door, Method::GET, &path, headers, "").await;
    let status = response.status();
    let Ok(Read::Whole(body)) = read_body(response.into_body(), BATCH_BODY_LIMIT).await else {
        return None;
    };
    let answers: Vec<Value> = serde_json::from_slice(&body).ok()?;
    (answers.len() == calls.len()).then_some((status, answers))
}

async fn chat_trpc(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    let path = request.uri().path();
    if (door.ctx.next_host_only || door.ctx.next_node_chatless)
        && request.method() == Method::POST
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
        return fallback(State(door), request).await;
    }
    let uri = request.uri().clone();
    let headers = request.headers().clone();
    let native = request
        .extensions()
        .get::<Arc<crate::native_chat::NativeChat>>()
        .cloned();
    let chatless = door.ctx.next_node_chatless;
    let Some((calls, batch)) = chat_queries(&uri, chatless) else {
        return fallback(State(door), request).await;
    };
    let native_live = match &native {
        Some(native) => native.live_terminals().await,
        None => Vec::new(),
    };
    // Node answers that a chat running here is stopped, and the pane then closes and reopens it.
    let asks: Vec<bool> = calls
        .iter()
        .map(|call| {
            call.query.as_ref().is_some_and(|query| {
                query.asks_if_live(native_live.iter().map(|(id, _)| id.as_str()))
            })
        })
        .collect();
    let only_here = asks.contains(&true);
    let answer = async {
        let mut answers: Vec<Option<Value>> = calls.iter().map(|_| None).collect();
        let (mut here, mut queries, mut elsewhere) = (Vec::new(), Vec::new(), Vec::new());
        for (index, call) in calls.into_iter().enumerate() {
            match call.query {
                Some(query) => {
                    here.push((index, call.path, call.input));
                    queries.push(query);
                }
                None => elsewhere.push((index, call.path, call.input)),
            }
        }
        // Answered by the chats' own host: what git or an agent says, not `chat.db`.
        let (asked, mut elsewhere): (Vec<_>, Vec<_>) =
            elsewhere.into_iter().partition(|(_, path, input)| {
                let of_rust = || {
                    let id = input["sessionId"].as_str();
                    id.is_some_and(crate::chat_journal::rust_owned)
                };
                // With no original, a harness not run here cannot list its history.
                (path == "discoverSessions"
                    && (native.is_some() || door.ctx.next_host_only || chatless))
                    || (path == "getTurnChanges"
                        && native.is_some()
                        && (of_rust() || door.ctx.next_node_chatless))
            });
        if !chatless
            && ((here.is_empty() && asked.is_empty()) || (!elsewhere.is_empty() && !only_here))
        {
            return None;
        }
        if !here.is_empty() {
            let mut live = door.chat_live().await?;
            live.extend(native_live);
            let read =
                crate::chat_reads::answer(door.ctx.db_path.as_deref(), queries, live, chatless)
                    .await?;
            for (call, answer) in here.into_iter().zip(read) {
                match answer {
                    Some(_) => {
                        door.rust_calls.fetch_add(1, Ordering::Relaxed);
                        answers[call.0] = answer;
                    }
                    None if chatless || (only_here && !asks[call.0]) => elsewhere.push(call),
                    None => return None,
                }
            }
        }
        // Last, since each list starts an agent. A chat opens with the changes of all its turns.
        let no_node = door.ctx.next_host_only || chatless;
        let asked = asked.into_iter().map(|call| {
            let native = native.as_ref();
            async move {
                let answer = match call.1.as_str() {
                    "getTurnChanges" => native?.turn_changes(&call.2).await,
                    _ => match native {
                        Some(native) => native.discover(&call.2).await,
                        None => None,
                    }
                    .or_else(|| no_node.then(|| json!({"supported":false,"sessions":[]}))),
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
                (call, None) if chatless || only_here => elsewhere.push(call),
                _ => return None,
            }
        }
        let mut status = StatusCode::OK;
        if chatless && !elsewhere.is_empty() {
            status = if elsewhere.len() == answers.len() {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::MULTI_STATUS
            };
            for (index, path, _) in elsewhere.drain(..) {
                answers[index] = Some(json!({"error":{"message":NO_CHAT_CALL_HERE,"code":-32004,
                    "data":{"code":"NOT_FOUND","httpStatus":404,"path":path}}}));
            }
        }
        if !elsewhere.is_empty() {
            let (node_status, node) = node_chat_answers(&door, &headers, &elsewhere).await?;
            if node_status != StatusCode::OK {
                status = StatusCode::MULTI_STATUS;
            }
            for ((index, ..), answer) in elsewhere.into_iter().zip(node) {
                answers[index] = Some(answer);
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
        if only_here || chatless {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        return fallback(State(door), request).await;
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
    if is_websocket(request.headers()) {
        return fallback(State(door), request).await;
    }
    let (mut parts, body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    let body = match read_body(body, BATCH_BODY_LIMIT).await {
        Ok(Read::Whole(body)) => body,
        Ok(Read::TooLarge(body)) => {
            door.count_whole(parts.uri.path());
            return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
        }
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
    // tRPC reads a JSON body only for `application/json`; GET falls back to JSON. Any other
    // content type is the original's to answer (UNSUPPORTED_MEDIA_TYPE, or form data).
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
    // only by POST. Anything else is the original's to refuse.
    let method_ok = parts.method == Method::POST
        || (parts.method == Method::GET
            && calls
                .as_ref()
                .is_some_and(|c| !c.iter().any(|c| procedures::is_mutation(&c.path))));
    let (Some(calls), true, true, true) = (calls, wants_stream || plain, method_ok, json_body)
    else {
        if parts.method != Method::OPTIONS {
            door.count_whole(parts.uri.path());
        }
        return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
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
        .map(|call| {
            procedures::lookup(&call.path, &door.ctx).filter(|p| !p.protected || authenticated)
        })
        .collect();
    let mut here = answered_here.iter().filter(|p| p.is_some()).count() as u64;
    // A batch of mutations: tRPC starts its calls together, and the ones that write without
    // waiting write in the order sent. Split between two hosts not even that holds, so such a
    // batch goes to the original whole; one Rust answers runs its calls one after another.
    let in_order = calls.len() > 1 && calls.iter().any(|c| procedures::is_mutation(&c.path));
    // A plain answer is not spliced from two hosts either. A plain `health.check` is the CLI and
    // the desktop asking whether the original itself still answers; with `next_self_start` this
    // host is the one asked about.
    let probe = |path: &str| plain && path == "health.check" && !door.ctx.self_starts();
    if (in_order || plain) && here < calls.len() as u64
        || calls.iter().any(|call| probe(&call.path))
    {
        here = 0;
    }
    door.rust_calls.fetch_add(here, Ordering::Relaxed);
    for (call, procedure) in calls.iter().zip(&answered_here) {
        if probe(&call.path) {
            door.probe_calls.fetch_add(1, Ordering::Relaxed);
        } else if here == 0 || procedure.is_none() {
            door.count_original(&call.path);
        }
    }
    if here == 0 {
        return proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await;
    }

    let reads_chats = calls.iter().zip(&answered_here).any(|(call, here)| {
        let chats = ["sessions.", "skillLearning.", "accountPools."];
        here.is_some()
            && (call.path != "sessions.installedAgents"
                && chats.iter().any(|router| call.path.starts_with(router))
                // The chats on the terminal a pane's close ends, or a chat tab shows (7-2).
                || matches!(call.path.as_str(), "panes.close" | "panes.newTab")
                    && door.ctx.next_panes_chat)
    });
    if reads_chats {
        caller.chats = door.chat_live().await;
        caller.native = door.native.get().cloned();
        if let (Some(chats), Some(native)) = (&mut caller.chats, &caller.native) {
            chats.extend(native.live_terminals().await);
        }
    }
    // A create's first chats start in this host's chats (7-13b).
    let creates = calls
        .iter()
        .zip(&answered_here)
        .any(|(call, here)| here.is_some() && call.path.starts_with("workspaces.create"));
    if creates && door.ctx.next_first_agents {
        caller.native = door.native.get().cloned();
    }
    if plain {
        // For a call Rust hands back to the original.
        let stream = HeaderValue::from_static("application/jsonl");
        parts.headers.insert("trpc-accept", stream);
    }
    let (tx, mut rx) = mpsc::unbounded_channel::<Bytes>();
    // Dropped with the answer stream, when the client has gone.
    let (reader, gone) = tokio::sync::watch::channel(());
    caller.gone = procedures::Gone::watching(gone);
    let ids = Arc::new(Mutex::new(ChunkIds::after_head(calls.len())));
    let _ = tx.send(Bytes::from(trpc::head_line(calls.len())));

    let mut elsewhere: Vec<(usize, Call)> = Vec::new();
    let mut in_sequence: Vec<(usize, Call, procedures::Procedure)> = Vec::new();
    for (index, (call, procedure)) in calls.into_iter().zip(answered_here).enumerate() {
        match procedure {
            Some(procedure) if in_order => in_sequence.push((index, call, procedure)),
            Some(procedure) => {
                let turn = Turn {
                    door: door.clone(),
                    tx: tx.clone(),
                    ids: ids.clone(),
                    headers: parts.headers.clone(),
                    caller: caller.clone(),
                };
                tokio::spawn(async move { turn.answer(index, call, procedure).await });
            }
            None => elsewhere.push((index, call)),
        }
    }
    if !in_sequence.is_empty() {
        let turn = Turn {
            door: door.clone(),
            tx: tx.clone(),
            ids: ids.clone(),
            headers: parts.headers.clone(),
            caller: caller.clone(),
        };
        tokio::spawn(async move {
            for (index, call, procedure) in in_sequence {
                turn.answer(index, call, procedure).await;
            }
        });
    }
    if !elsewhere.is_empty() {
        let (door, tx, ids, headers) =
            (door.clone(), tx.clone(), ids.clone(), parts.headers.clone());
        tokio::spawn(async move { forward_calls(&door, &headers, elsewhere, &tx, &ids).await });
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
            if line.is_empty() {
                return StatusCode::BAD_GATEWAY.into_response();
            }
            lines.extend_from_slice(&line);
        }
        drop(reader);
        let answer = trpc::plain_answer(&String::from_utf8_lossy(&lines), batch);
        return match answer {
            Ok((status, answer)) => (
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                response_headers,
                axum::Json(answer),
            )
                .into_response(),
            Err(error) => {
                eprintln!("[front-door] could not write a plain answer: {error}");
                StatusCode::BAD_GATEWAY.into_response()
            }
        };
    }
    let stream = futures_util::stream::unfold((rx, reader), |(mut rx, reader)| async move {
        let bytes = rx.recv().await?;
        if bytes.is_empty() {
            let broken = std::io::Error::other("the original host-service broke off its answer");
            // Nothing follows a broken stream.
            rx.close();
            return Some((Err(broken), (rx, reader)));
        }
        Some((Ok(bytes), (rx, reader)))
    });
    (response_headers, Body::from_stream(stream)).into_response()
}

/// Sent in place of a line to break the response off. Lines are never empty.
const BREAK: Bytes = Bytes::new();

/// Sends the calls Rust does not answer to the original as one batch, and splices its
/// stream into ours.
async fn forward_calls(
    door: &FrontDoor,
    headers: &HeaderMap,
    calls: Vec<(usize, Call)>,
    tx: &mpsc::UnboundedSender<Bytes>,
    ids: &Mutex<ChunkIds>,
) {
    let paths: Vec<&str> = calls.iter().map(|(_, c)| c.path.as_str()).collect();
    let body: Map<String, Value> = calls
        .iter()
        .enumerate()
        .filter_map(|(i, (_, c))| c.input.clone().map(|input| (i.to_string(), input)))
        .collect();
    if door.upstream.is_empty() {
        for (index, call) in &calls {
            let error = trpc::internal_error(&call.path, NO_ORIGINAL);
            let _ = tx.send(Bytes::from(trpc::error_line(
                *index,
                &error,
                &BTreeMap::new(),
            )));
        }
        return;
    }
    let url = format!("{}/trpc/{}?batch=1", door.upstream, paths.join(","));
    let mut request = door.client.post(url).body(Value::Object(body).to_string());
    for (name, value) in headers.iter().filter(|(n, _)| forwardable(n)) {
        request = request.header(name, value);
    }
    request = request.header(header::CONTENT_TYPE, "application/json");

    let fail_all = |message: String| {
        for (index, call) in &calls {
            let _ = tx.send(Bytes::from(trpc::error_line(
                *index,
                &trpc::internal_error(&call.path, &message),
                &BTreeMap::new(),
            )));
        }
    };
    let upstream = match request.send().await {
        Ok(upstream) if upstream.status().is_success() => upstream,
        Ok(upstream) => {
            return fail_all(format!(
                "original host-service answered {}",
                upstream.status()
            ));
        }
        Err(error) => {
            if error.is_connect() {
                door.ctx.forget_original_version();
            }
            return fail_all(format!("original host-service: {error}"));
        }
    };
    let mut renumber = Renumber::new(calls.iter().map(|(i, _)| *i).collect());
    // Bytes, not text: a UTF-8 character can be split across two network chunks.
    let mut pending: Vec<u8> = Vec::new();
    let mut body = upstream.bytes_stream();
    while let Some(chunk) = body.next().await {
        let Ok(chunk) = chunk else {
            // The original broke off its answer, as it does when superjson throws while
            // writing one: break ours too, so the client fails the same way.
            let _ = tx.send(BREAK);
            return;
        };
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=end).collect();
            let rewritten = match (std::str::from_utf8(&raw), ids.lock()) {
                (Ok(raw), Ok(mut ids)) => renumber.line(raw, &mut ids),
                (Err(error), _) => Err(error.to_string()),
                (_, Err(_)) => Err("chunk ids poisoned".into()),
            };
            match rewritten {
                Ok(Some(line)) => {
                    let _ = tx.send(Bytes::from(line));
                }
                Ok(None) => {}
                Err(error) => eprintln!("[front-door] dropped a line from the original: {error}"),
            }
        }
    }
    for index in renumber.unsettled() {
        let path = calls
            .iter()
            .find(|(i, _)| *i == index)
            .map_or("", |(_, c)| c.path.as_str());
        let message = "original host-service closed the stream before answering";
        let _ = tx.send(Bytes::from(trpc::error_line(
            index,
            &trpc::internal_error(path, message),
            &BTreeMap::new(),
        )));
    }
}

fn is_websocket(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

async fn fallback(State(door): State<Arc<FrontDoor>>, request: Request) -> Response {
    // Node serves no chat route with Node chatless (7-r7); its `cors()` still answers preflights.
    if door.ctx.next_node_chatless
        && request.method() != Method::OPTIONS
        && request.uri().path().starts_with("/chat-v3/")
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let is_websocket = is_websocket(request.headers());
    let (mut parts, body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    if is_websocket {
        return match WebSocketUpgrade::from_request_parts(&mut parts, &door).await {
            Ok(upgrade) => {
                if let Some((resume_path, replay)) =
                    chat_stream_prefix(&door, &parts.uri, &parts.headers).await
                    && let Ok((upstream, protocol)) =
                        connect_ws(&door, &resume_path, &parts.headers).await
                {
                    return upgrade_ws(
                        upgrade,
                        upstream,
                        protocol,
                        replay,
                        Takers::default(),
                        None,
                    );
                }
                proxy_ws(&door, &path_and_query, &parts.headers, upgrade).await
            }
            Err(rejection) => rejection.into_response(),
        };
    }
    let body = reqwest::Body::wrap_stream(body.into_data_stream());
    proxy_http(&door, parts.method, &path_and_query, &parts.headers, body).await
}

async fn chat_stream_prefix(
    door: &FrontDoor,
    uri: &axum::http::Uri,
    headers: &HeaderMap,
) -> Option<(String, Vec<serde_json::Value>)> {
    use crate::chat_db;

    let path = uri.path();
    let id = path
        .strip_prefix("/chat-v3/sessions/")?
        .strip_suffix("/stream")?;
    if id.is_empty() || id.contains('/') {
        return None;
    }
    let id = percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .ok()?
        .into_owned();
    let mut url = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
    let mut params = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if params
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return None;
        }
    }
    if !door.authenticated(headers)
        && !params
            .get("token")
            .is_some_and(|token| !token.is_empty() && door.matches_secret(token))
    {
        return None;
    }
    let since = match params.get("since") {
        Some(raw) => Some(chat_db::parse_cursor(raw)?),
        None => None,
    };
    let nested = params
        .get("nestedSubagents")
        .is_some_and(|value| value == "1");
    door.chat_live().await?;
    let replay = chat_db::read_chat_db(door.ctx.db_path.as_deref(), move |conn| {
        chat_db::replay_closed_stream(conn, &id, since.as_ref(), nested)
    })
    .await??;
    let cursor: chat_db::Cursor =
        serde_json::from_value(replay.last()?.get("cursor")?.clone()).ok()?;
    params.insert("since".into(), format!("{}:{}", cursor.epoch, cursor.seq));
    url.query_pairs_mut().clear().extend_pairs(params);
    Some((format!("{}?{}", path, url.query()?), replay))
}

const WS_FORWARDED: [&str; 4] = [
    "authorization",
    "sec-websocket-protocol",
    "origin",
    "cookie",
];

async fn proxy_ws(
    door: &FrontDoor,
    path_and_query: &str,
    headers: &HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let events = path_and_query.split('?').next() == Some("/events");
    let ctx = &door.ctx;
    if events && ctx.next_events_direct && ctx.next_events && ctx.next_file_events {
        if !door.ws_authenticated(path_and_query, headers) {
            return unauthorized();
        }
        door.rust_calls.fetch_add(1, Ordering::Relaxed);
        let broadcasts = door.events.subscribe();
        let takers = Takers {
            git: Some(git_watcher::Client::new(door.git_watcher.clone())),
            files: Some(crate::file_events::Client::new(
                door.ctx.clone(),
                door.file_watches.clone(),
            )),
        };
        return upgrade.on_upgrade(move |client| pump(client, None, takers, Some(broadcasts)));
    }
    // Before the original answers: what it broadcasts meanwhile is kept for this client.
    let broadcasts = (events && door.ctx.next_events).then(|| door.events.subscribe());
    match connect_ws(door, path_and_query, headers).await {
        Ok((upstream, protocol)) => {
            let git = events.then(|| git_watcher::Client::new(door.git_watcher.clone()));
            let files = (events && door.ctx.next_file_events).then(|| {
                crate::file_events::Client::new(door.ctx.clone(), door.file_watches.clone())
            });
            let takers = Takers { git, files };
            upgrade_ws(upgrade, upstream, protocol, Vec::new(), takers, broadcasts)
        }
        Err(tungstenite::Error::Http(response)) => StatusCode::from_u16(response.status().as_u16())
            .unwrap_or(StatusCode::BAD_GATEWAY)
            .into_response(),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            format!("original host-service: {error}"),
        )
            .into_response(),
    }
}

async fn connect_ws(
    door: &FrontDoor,
    path_and_query: &str,
    headers: &HeaderMap,
) -> Result<(Upstream, Option<String>), tungstenite::Error> {
    if door.upstream.is_empty() {
        let refused = tungstenite::http::Response::builder()
            .status(StatusCode::SERVICE_UNAVAILABLE.as_u16())
            .body(None)
            .map_err(tungstenite::Error::HttpFormat)?;
        return Err(tungstenite::Error::Http(Box::new(refused)));
    }
    let url = format!(
        "{}{}",
        door.upstream.replacen("http", "ws", 1),
        path_and_query
    );
    let mut request = url.into_client_request()?;
    for (name, value) in headers.iter() {
        if WS_FORWARDED.contains(&name.as_str()) || name.as_str().starts_with("x-organon-") {
            request.headers_mut().insert(name.clone(), value.clone());
        }
    }
    let (upstream, response) = tokio_tungstenite::connect_async(request).await?;
    let protocol = response
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    Ok((upstream, protocol))
}

fn upgrade_ws(
    upgrade: WebSocketUpgrade,
    upstream: Upstream,
    protocol: Option<String>,
    replay: Vec<Value>,
    takers: Takers,
    broadcasts: Option<Broadcasts>,
) -> Response {
    let upgrade = match protocol {
        Some(protocol) => upgrade.protocols([protocol]),
        None => upgrade,
    };
    // Keep Node subscribed from the last replayed cursor: a closed session can still settle or resume.
    upgrade.on_upgrade(move |mut client| async move {
        for envelope in replay {
            if client
                .send(ws::Message::Text(envelope.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
        }
        pump(client, Some(upstream), takers, broadcasts).await;
    })
}

type Broadcasts = tokio::sync::broadcast::Receiver<ws::Utf8Bytes>;

/// What this host answers of an `/events` client's own messages, instead of the original.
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
