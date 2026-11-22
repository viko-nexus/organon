//! The host: watchers, the refs sweep, and the HTTP and WebSocket server.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{RwLock, broadcast, mpsc};

use crate::db::Workspace;
use crate::git::{self, StatusSummary, WorkspaceRefs};

/// Matches GitWatcher's per-workspace debounce in host-service.
const DEBOUNCE: Duration = Duration::from_millis(300);

pub struct Host {
    workspaces: Vec<Workspace>,
    secret: String,
    refs: RwLock<HashMap<String, WorkspaceRefs>>,
    status: RwLock<HashMap<String, StatusSummary>>,
    events: broadcast::Sender<String>,
}

impl Host {
    pub fn new(workspaces: Vec<Workspace>, secret: String) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        Arc::new(Self {
            workspaces,
            secret,
            refs: RwLock::default(),
            status: RwLock::default(),
            events,
        })
    }

    fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    /// The workspace whose worktree holds `path`, longest match first.
    fn owner_of(&self, path: &Path) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .filter(|w| path.starts_with(&w.worktree_path))
            .max_by_key(|w| w.worktree_path.as_os_str().len())
    }

    async fn sync_refs(&self, workspace: &Workspace) {
        match git::read_workspace_refs(&workspace.worktree_path).await {
            Ok(refs) => {
                self.refs.write().await.insert(workspace.id.clone(), refs);
            }
            Err(error) => eprintln!("[host] refs failed for {}: {error:#}", workspace.id),
        }
    }

    /// The PR sweep: every non-session workspace, one at a time.
    pub async fn sweep_refs(&self) {
        for workspace in self.workspaces.iter().filter(|w| !w.is_session()) {
            self.sync_refs(workspace).await;
        }
    }

    async fn on_changed(&self, workspace_id: &str) {
        self.status.write().await.remove(workspace_id);
        if let Some(workspace) = self.workspace(workspace_id)
            && !workspace.is_session()
        {
            self.sync_refs(workspace).await;
        }
        let _ = self
            .events
            .send(json!({ "type": "git:changed", "workspaceId": workspace_id }).to_string());
    }

    fn secret_matches(&self, candidate: &str) -> bool {
        let (a, b) = (self.secret.as_bytes(), candidate.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

/// Paths whose changes cannot affect `git status`.
fn is_noise(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "node_modules")
        || path
            .to_str()
            .is_some_and(|p| p.contains("/.git/objects/") || p.ends_with(".git/index.lock"))
}

/// Watches every workspace (FSEvents on macOS) and debounces changes per workspace.
pub fn start_watching(host: Arc<Host>) -> Result<RecommendedWatcher> {
    let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            for path in event.paths {
                let _ = tx.send(path);
            }
        }
    })?;
    for workspace in &host.workspaces {
        if let Err(error) = watcher.watch(&workspace.worktree_path, RecursiveMode::Recursive) {
            eprintln!(
                "[host] cannot watch {}: {error}",
                workspace.worktree_path.display()
            );
        }
    }

    tokio::spawn(async move {
        let mut pending: HashSet<String> = HashSet::new();
        loop {
            let next = if pending.is_empty() {
                rx.recv().await
            } else {
                match tokio::time::timeout(DEBOUNCE, rx.recv()).await {
                    Ok(path) => path,
                    Err(_) => {
                        for id in pending.drain() {
                            host.on_changed(&id).await;
                        }
                        continue;
                    }
                }
            };
            let Some(path) = next else { break };
            if is_noise(&path) {
                continue;
            }
            if let Some(workspace) = host.owner_of(&path) {
                pending.insert(workspace.id.clone());
            }
        }
    });
    Ok(watcher)
}

pub fn start_sweep(host: Arc<Host>, every: Duration) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(every);
        loop {
            ticker.tick().await;
            host.sweep_refs().await;
        }
    });
}

async fn require_secret(State(host): State<Arc<Host>>, request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match token {
        Some(token) if host.secret_matches(token) => next.run(request).await,
        _ => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn health(State(host): State<Arc<Host>>) -> impl IntoResponse {
    Json(json!({ "ok": true, "workspaces": host.workspaces.len() }))
}

async fn list_workspaces(State(host): State<Arc<Host>>) -> impl IntoResponse {
    let refs = host.refs.read().await;
    let list: Vec<_> = host
        .workspaces
        .iter()
        .map(|w| json!({ "id": w.id, "name": w.name, "type": w.kind, "refs": refs.get(&w.id) }))
        .collect();
    Json(list)
}

async fn workspace_refs(State(host): State<Arc<Host>>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(workspace) = host.workspace(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !host.refs.read().await.contains_key(&id) {
        host.sync_refs(workspace).await;
    }
    Json(host.refs.read().await.get(&id).cloned()).into_response()
}

async fn workspace_status(State(host): State<Arc<Host>>, UrlPath(id): UrlPath<String>) -> Response {
    let Some(workspace) = host.workspace(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(cached) = host.status.read().await.get(&id) {
        return Json(cached.clone()).into_response();
    }
    match git::read_status(&workspace.worktree_path).await {
        Ok(summary) => {
            host.status.write().await.insert(id, summary.clone());
            Json(summary).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}")).into_response(),
    }
}

#[derive(Deserialize)]
struct EventsQuery {
    token: Option<String>,
}

async fn events(
    State(host): State<Arc<Host>>,
    Query(query): Query<EventsQuery>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !query.token.is_some_and(|t| host.secret_matches(&t)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let receiver = host.events.subscribe();
    upgrade.on_upgrade(move |socket| forward_events(socket, receiver))
}

async fn forward_events(mut socket: WebSocket, mut receiver: broadcast::Receiver<String>) {
    loop {
        tokio::select! {
            event = receiver.recv() => match event {
                Ok(text) => {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            },
            incoming = socket.recv() => if !matches!(incoming, Some(Ok(_))) { break },
        }
    }
}

pub fn router(host: Arc<Host>) -> Router {
    let protected = Router::new()
        .route("/workspaces", get(list_workspaces))
        .route("/workspaces/{id}/refs", get(workspace_refs))
        .route("/workspaces/{id}/status", get(workspace_status))
        .route_layer(middleware::from_fn_with_state(host.clone(), require_secret));
    Router::new()
        .route("/health", get(health))
        .route("/events", get(events))
        .merge(protected)
        .with_state(host)
}
