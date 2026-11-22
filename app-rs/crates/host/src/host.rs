//! The host: watchers, the refs sweep, and the HTTP and WebSocket server.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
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
use tokio::time::Instant;

use crate::db::Workspace;
use crate::git::{self, StatusSummary, WorkspaceRefs};

/// Batches with worktree edits; each new event restarts the window (`DEBOUNCE_MS` in git-watcher.ts).
const WORKTREE_DEBOUNCE: Duration = Duration::from_millis(300);
/// `.git/`-only batches; armed by the first event, not restarted (`GIT_DIR_DEBOUNCE_MS`).
const GIT_DIR_DEBOUNCE: Duration = Duration::from_millis(1_000);
/// The PR runtime's safety-net sweep (`SAFETY_NET_INTERVAL_MS` in pull-requests.ts).
const DEFAULT_SWEEP: Duration = Duration::from_secs(300);

pub struct Host {
    workspaces: Vec<Workspace>,
    secret: String,
    refs: RwLock<HashMap<String, WorkspaceRefs>>,
    status: RwLock<HashMap<String, StatusSummary>>,
    /// Bumped on every change, so a read that started before it does not cache stale data.
    generations: Mutex<HashMap<String, u64>>,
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
            generations: Mutex::default(),
            events,
        })
    }

    fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    fn generation(&self, id: &str) -> u64 {
        self.generations
            .lock()
            .map_or(0, |map| map.get(id).copied().unwrap_or(0))
    }

    fn bump_generation(&self, id: &str) {
        if let Ok(mut map) = self.generations.lock() {
            *map.entry(id.to_owned()).or_default() += 1;
        }
    }

    async fn sync_refs(&self, workspace: &Workspace) {
        let started = self.generation(&workspace.id);
        match git::read_workspace_refs(&workspace.worktree_path).await {
            Ok(refs) => {
                let mut cache = self.refs.write().await;
                if self.generation(&workspace.id) == started {
                    cache.insert(workspace.id.clone(), refs);
                }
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
        self.bump_generation(workspace_id);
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

/// `ORGANON_NEXT_SWEEP_SECS`: unset means 5 minutes; zero or garbage is refused.
pub fn sweep_interval(value: Option<&str>) -> Result<Duration> {
    let Some(value) = value else {
        return Ok(DEFAULT_SWEEP);
    };
    let secs: u64 = value
        .parse()
        .with_context(|| format!("sweep interval {value:?} is not a number of seconds"))?;
    if secs == 0 {
        bail!("sweep interval must be at least 1 second");
    }
    Ok(Duration::from_secs(secs))
}

/// Port of `isStatusRelevantGitDirEvent`: `.git/`-relative paths whose change can affect status.
fn is_status_relevant_git_dir_path(relative: &Path) -> bool {
    let Some(first) = relative.components().next() else {
        return true;
    };
    if relative.as_os_str() == "FETCH_HEAD" {
        return false;
    }
    !matches!(first.as_os_str().to_str(), Some("objects" | "lfs" | "logs"))
}

enum Change {
    Worktree,
    GitDir,
}

/// What the watcher knows about one workspace.
struct Watched {
    id: String,
    worktree: PathBuf,
    git_dir: Option<PathBuf>,
}

/// Which workspace a path belongs to, and whether it is a worktree or a `.git/` change.
/// The longest matching root wins, so a linked worktree's git dir inside the main
/// repository belongs to the linked worktree, not to the main one. Paths that cannot
/// change `git status` under the winning root are dropped.
fn classify<'a>(watched: &'a [Watched], path: &Path) -> Option<(&'a str, Change)> {
    let mut best: Option<(&Watched, &Path, bool)> = None;
    let longer = |root: &Path, best: &Option<(&Watched, &Path, bool)>| {
        best.is_none_or(|(_, b, _)| root.as_os_str().len() > b.as_os_str().len())
    };
    for w in watched {
        if let Some(git_dir) = &w.git_dir
            && path.starts_with(git_dir)
            && longer(git_dir, &best)
        {
            best = Some((w, git_dir, true));
        }
        if path.starts_with(&w.worktree) && longer(&w.worktree, &best) {
            best = Some((w, &w.worktree, false));
        }
    }
    let (w, root, is_git_dir) = best?;
    let relative = path.strip_prefix(root).ok()?;
    if is_git_dir {
        is_status_relevant_git_dir_path(relative).then_some((w.id.as_str(), Change::GitDir))
    } else {
        let noise = relative
            .components()
            .any(|c| c.as_os_str() == "node_modules");
        (!noise).then_some((w.id.as_str(), Change::Worktree))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(id: &str, worktree: &str, git_dir: &str) -> Watched {
        Watched {
            id: id.into(),
            worktree: worktree.into(),
            git_dir: Some(git_dir.into()),
        }
    }

    #[test]
    fn classifies_by_the_longest_root_in_any_order() {
        let main = watched("main", "/r", "/r/.git");
        let linked = watched("linked", "/w/l", "/r/.git/worktrees/l");
        for list in [
            [main, linked],
            [
                watched("linked", "/w/l", "/r/.git/worktrees/l"),
                watched("main", "/r", "/r/.git"),
            ],
        ] {
            let id = |p: &str| {
                classify(&list, Path::new(p)).map(|(id, c)| (id, matches!(c, Change::GitDir)))
            };
            assert_eq!(id("/r/.git/worktrees/l/HEAD"), Some(("linked", true)));
            assert_eq!(id("/r/.git/worktrees/l/logs/HEAD"), None);
            assert_eq!(id("/r/.git/index"), Some(("main", true)));
            assert_eq!(id("/r/.git/objects/ab/cdef"), None);
            assert_eq!(id("/r/.git/FETCH_HEAD"), None);
            assert_eq!(id("/r/src/a.rs"), Some(("main", false)));
            assert_eq!(id("/r/node_modules/x/index.js"), None);
            assert_eq!(id("/w/l/b.rs"), Some(("linked", false)));
            assert_eq!(id("/elsewhere/c.rs"), None);
        }
    }

    #[test]
    fn git_dir_batches_are_anchored_and_worktree_batches_restart() {
        let now = Instant::now();
        let mut batches = HashMap::new();
        schedule(&mut batches, "w", Change::GitDir, now);
        schedule(
            &mut batches,
            "w",
            Change::GitDir,
            now + Duration::from_millis(900),
        );
        assert_eq!(batches["w"].deadline, now + GIT_DIR_DEBOUNCE);
        schedule(
            &mut batches,
            "w",
            Change::Worktree,
            now + Duration::from_millis(950),
        );
        assert!(!batches["w"].git_dir_only);
        assert_eq!(
            batches["w"].deadline,
            now + Duration::from_millis(950) + WORKTREE_DEBOUNCE
        );
    }
}

struct Batch {
    git_dir_only: bool,
    deadline: Instant,
}

/// Per-workspace debounce, as `scheduleFlush` in git-watcher.ts.
fn schedule(batches: &mut HashMap<String, Batch>, id: &str, change: Change, now: Instant) {
    match (batches.get_mut(id), change) {
        (Some(batch), Change::GitDir) if batch.git_dir_only => {}
        (Some(batch), _) => {
            batch.git_dir_only = false;
            batch.deadline = now + WORKTREE_DEBOUNCE;
        }
        (None, Change::GitDir) => {
            batches.insert(
                id.to_owned(),
                Batch {
                    git_dir_only: true,
                    deadline: now + GIT_DIR_DEBOUNCE,
                },
            );
        }
        (None, Change::Worktree) => {
            batches.insert(
                id.to_owned(),
                Batch {
                    git_dir_only: false,
                    deadline: now + WORKTREE_DEBOUNCE,
                },
            );
        }
    }
}

enum Signal {
    Path(PathBuf),
    /// The OS dropped events: everything may have changed.
    Rescan,
}

/// Watches every workspace's worktree and git dir (FSEvents on macOS).
pub async fn start_watching(host: Arc<Host>) -> Result<RecommendedWatcher> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Signal>();
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(event) if event.need_rescan() => {
                let _ = tx.send(Signal::Rescan);
            }
            Ok(event) => {
                for path in event.paths {
                    let _ = tx.send(Signal::Path(path));
                }
            }
            Err(error) => {
                eprintln!("[host] watcher error, rescanning: {error}");
                let _ = tx.send(Signal::Rescan);
            }
        })?;

    let mut watched = Vec::with_capacity(host.workspaces.len());
    for workspace in &host.workspaces {
        let worktree = workspace.worktree_path.clone();
        if let Err(error) = watcher.watch(&worktree, RecursiveMode::Recursive) {
            eprintln!("[host] cannot watch {}: {error}", worktree.display());
        }
        let git_dir = git::absolute_git_dir(&worktree).await.ok();
        if let Some(dir) = git_dir.as_ref().filter(|dir| !dir.starts_with(&worktree))
            && let Err(error) = watcher.watch(dir, RecursiveMode::Recursive)
        {
            eprintln!("[host] cannot watch {}: {error}", dir.display());
        }
        watched.push(Watched {
            id: workspace.id.clone(),
            worktree,
            git_dir,
        });
    }

    tokio::spawn(async move {
        let mut batches: HashMap<String, Batch> = HashMap::new();
        loop {
            let earliest = batches.values().map(|b| b.deadline).min();
            let signal = match earliest {
                None => rx.recv().await,
                Some(deadline) => match tokio::time::timeout_at(deadline, rx.recv()).await {
                    Ok(signal) => signal,
                    Err(_) => {
                        let now = Instant::now();
                        let due: Vec<String> = batches
                            .iter()
                            .filter(|(_, b)| b.deadline <= now)
                            .map(|(id, _)| id.clone())
                            .collect();
                        for id in due {
                            batches.remove(&id);
                            host.on_changed(&id).await;
                        }
                        continue;
                    }
                },
            };
            let now = Instant::now();
            match signal {
                None => break,
                Some(Signal::Rescan) => {
                    for w in &watched {
                        schedule(&mut batches, &w.id, Change::Worktree, now);
                    }
                }
                Some(Signal::Path(path)) => {
                    if let Some((id, change)) = classify(&watched, &path) {
                        schedule(&mut batches, id, change, now);
                    }
                }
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
    let started = host.generation(&id);
    match git::read_status(&workspace.worktree_path).await {
        Ok(summary) => {
            let mut cache = host.status.write().await;
            if host.generation(&id) == started {
                cache.insert(id, summary.clone());
            }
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
                // Missed events: tell the client to refetch everything.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let resync = json!({ "type": "resync" }).to_string();
                    if socket.send(Message::Text(resync.into())).await.is_err() {
                        break;
                    }
                }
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
