//! `fs:watch`, `fs:unwatch`, `fs:watch-file` and `fs:unwatch-file` on `/events`, answered here
//! (`ORGANON_NEXT_FILE_EVENTS=1`, 6-4f-b): event-bus.ts's per-client watches, with its frames
//! and error messages. The original gets every other message as before.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::extract::ws::Utf8Bytes;
use notify::{RecursiveMode, Watcher};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use crate::file_watch::{FsEvent, Kind, Raw, Stopping, Watches};
use crate::node_path;
use crate::procedures::Ctx;

/// `MAX_FILE_WATCHES_PER_CLIENT`.
const MOST_FILE_WATCHES: usize = 256;
/// watch-file.ts's `DEBOUNCE_MS` and `RECREATION_POLL_MS`.
const SETTLE: Duration = Duration::from_millis(75);
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(2)
};

enum Command {
    Watch(String),
    Unwatch(String),
    WatchFile(String, String),
    UnwatchFile(String, String),
}

/// What one `/events` connection watches, until it closes.
pub struct Client {
    commands: mpsc::UnboundedSender<Command>,
}

impl Client {
    /// The client, and the frames it has for the connection.
    pub fn new(ctx: Ctx, watches: Arc<Watches>) -> (Self, mpsc::UnboundedReceiver<Utf8Bytes>) {
        let (commands, received) = mpsc::unbounded_channel();
        let (out, frames) = mpsc::unbounded_channel();
        tokio::spawn(serve(ctx, watches, received, out));
        (Self { commands }, frames)
    }

    /// True for the four `fs:` commands; one that `parseClientMessage` would refuse is dropped.
    pub fn takes(&mut self, message: &str) -> bool {
        let Ok(Value::Object(message)) = serde_json::from_str(message) else {
            return false;
        };
        let text = |key: &str| message.get(key).and_then(Value::as_str).map(str::to_owned);
        let Some(kind) = message.get("type").and_then(Value::as_str) else {
            return false;
        };
        let command = match (kind, text("workspaceId"), text("absolutePath")) {
            ("fs:watch" | "fs:unwatch" | "fs:watch-file" | "fs:unwatch-file", None, _) => None,
            ("fs:watch", Some(id), _) => Some(Command::Watch(id)),
            ("fs:unwatch", Some(id), _) => Some(Command::Unwatch(id)),
            ("fs:watch-file", Some(id), Some(path)) => Some(Command::WatchFile(id, path)),
            ("fs:unwatch-file", Some(id), Some(path)) => Some(Command::UnwatchFile(id, path)),
            ("fs:watch-file" | "fs:unwatch-file", Some(_), None) => None,
            _ => return false,
        };
        if let Some(command) = command {
            let _ = self.commands.send(command);
        }
        true
    }
}

type Out = mpsc::UnboundedSender<Utf8Bytes>;

fn events_frame(workspace_id: &str, events: &[FsEvent]) -> Utf8Bytes {
    let frame = json!({ "type": "fs:events", "workspaceId": workspace_id, "events": events });
    frame.to_string().into()
}

fn error_frame(message: &str) -> Utf8Bytes {
    json!({ "type": "error", "message": message })
        .to_string()
        .into()
}

/// A task that stops when this is dropped.
struct Task(tokio::task::JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The client's watches, one command at a time; all stop when the connection closes.
async fn serve(
    ctx: Ctx,
    watches: Arc<Watches>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    out: Out,
) {
    let (failed_tx, mut failed) = mpsc::unbounded_channel::<(String, u64)>();
    let mut folders: HashMap<String, (u64, Task)> = HashMap::new();
    // `None`: the folder's watch already sees the file.
    let mut files: HashMap<String, Option<Task>> = HashMap::new();
    let mut started = 0;
    loop {
        let command = tokio::select! {
            command = commands.recv() => match command {
                Some(command) => command,
                None => return,
            },
            Some((id, n)) = failed.recv() => {
                if folders.get(&id).is_some_and(|(at, _)| *at == n) {
                    folders.remove(&id);
                }
                continue;
            }
        };
        match command {
            Command::Watch(id) => {
                if folders.contains_key(&id) {
                    continue;
                }
                let Some(root) = crate::procedures::workspace_root(&ctx, id.clone()).await else {
                    let _ = out.send(error_frame(&format!("Workspace not found: {id}")));
                    continue;
                };
                started += 1;
                let n = started;
                let (watches, out, failed) = (watches.clone(), out.clone(), failed_tx.clone());
                let workspace_id = id.clone();
                let task = tokio::spawn(async move {
                    match watches.subscribe(&root).await {
                        Ok(mut subscription) => {
                            while let Some(events) = subscription.events.recv().await {
                                if out.send(events_frame(&workspace_id, &events)).is_err() {
                                    return;
                                }
                            }
                        }
                        Err(message) => {
                            let _ = failed.send((workspace_id, n));
                            let _ = out.send(error_frame(&message));
                        }
                    }
                });
                folders.insert(id, (n, Task(task)));
            }
            Command::Unwatch(id) => {
                folders.remove(&id);
            }
            Command::WatchFile(id, path) => {
                let key = format!("{id}\0{path}");
                if files.contains_key(&key) {
                    continue;
                }
                if files.len() >= MOST_FILE_WATCHES {
                    let _ = out.send(error_frame("Too many file watches for this client"));
                    continue;
                }
                let Some(root) = crate::procedures::workspace_root(&ctx, id.clone()).await else {
                    let _ = out.send(error_frame(&format!("Workspace not found: {id}")));
                    continue;
                };
                let inside = format!("{}/", root.strip_suffix('/').unwrap_or(&root));
                if node_path::resolve(&[&path]).as_deref() != Some(path.as_str())
                    || !path.starts_with(&inside)
                {
                    let _ = out.send(error_frame("watch-file path must be inside the workspace"));
                    continue;
                }
                if !watches.is_path_pruned(&root, &path) {
                    files.insert(key, None);
                    continue;
                }
                let out = out.clone();
                let task = tokio::spawn(watch_file(path, move |event| {
                    let _ = out.send(events_frame(&id, &[event]));
                }));
                files.insert(key, Some(Task(task)));
            }
            Command::UnwatchFile(id, path) => {
                files.remove(&format!("{id}\0{path}"));
            }
        }
    }
}

fn nfc(path: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(path)
        .into_owned()
}

/// A watch of the file's folder, the file's real path. `None` when it could not start.
type FolderWatch = (Stopping, mpsc::UnboundedReceiver<Raw>, String);

/// The folder is watched, not the file: FSEvents follows the path through an atomic save.
async fn watch_folder_of(path: &str) -> Option<FolderWatch> {
    let path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let folder = path.parent()?.canonicalize().ok()?;
        let real = nfc(&folder.join(path.file_name()?).to_string_lossy());
        let (tx, rx) = mpsc::unbounded_channel();
        let mut watcher = notify::recommended_watcher(move |event: Raw| {
            let _ = tx.send(event);
        })
        .ok()?;
        watcher.watch(&folder, RecursiveMode::NonRecursive).ok()?;
        Some((Stopping(Some(watcher)), rx, real))
    })
    .await
    .ok()
    .flatten()
}

/// watch-file.ts `watchSingleFile`: a file the folder's watch cannot see. Every event is settled
/// against the disk `SETTLE` later. While the path is missing or a folder, it is looked at every
/// `POLL` instead (macOS does not report a watched folder's own deletion). The first look sends
/// nothing: the caller knows the file as it is.
// shortcut: one FSEvents stream, so one thread, per file; share one stream if many are open.
async fn watch_file(path: String, emit: impl Fn(FsEvent)) {
    let mut file = File {
        path,
        exists: false,
        folder_mtime: None,
        watch: None,
        poll_at: None,
    };
    match std::fs::metadata(&file.path) {
        Ok(meta) if meta.is_dir() => {
            file.exists = true;
            file.folder_mtime = meta.modified().ok();
            file.poll();
        }
        Ok(_) => {
            file.exists = true;
            file.watch = watch_folder_of(&file.path).await;
            if file.watch.is_none() {
                file.poll();
            }
        }
        Err(_) => file.poll(),
    }
    let mut settle_at: Option<Instant> = None;
    loop {
        let wake = [settle_at, file.poll_at].into_iter().flatten().min();
        let raw = tokio::select! {
            raw = async {
                match &mut file.watch {
                    Some((_, raw, _)) => raw.recv().await,
                    None => std::future::pending().await,
                }
            } => raw,
            () = async {
                match wake {
                    Some(at) => sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => None,
        };
        let now = Instant::now();
        if let (Some(raw), Some((_, _, real))) = (raw, &file.watch) {
            let ours = match raw {
                Ok(event) => {
                    event.need_rescan()
                        || event
                            .paths
                            .iter()
                            .any(|p| nfc(&p.to_string_lossy()) == *real)
                }
                Err(_) => true,
            };
            if ours && settle_at.is_none() {
                settle_at = Some(now + SETTLE);
            }
        }
        let settle_due = settle_at.is_some_and(|at| at <= now);
        let poll_due = file.poll_at.is_some_and(|at| at <= now);
        if poll_due {
            file.poll_at = Some(now + POLL);
        }
        if settle_due {
            settle_at = None;
        }
        if (settle_due || poll_due)
            && let Some(event) = file.settle().await
        {
            emit(event);
        }
    }
}

struct File {
    path: String,
    exists: bool,
    /// The folder's last modified time, while the path is one.
    folder_mtime: Option<SystemTime>,
    watch: Option<FolderWatch>,
    /// The next look, while polling.
    poll_at: Option<Instant>,
}

impl File {
    fn poll(&mut self) {
        self.poll_at.get_or_insert_with(|| Instant::now() + POLL);
    }

    fn event(&self, kind: Kind, is_directory: bool) -> FsEvent {
        FsEvent {
            kind,
            absolute_path: self.path.clone(),
            old_absolute_path: None,
            is_directory: Some(is_directory),
        }
    }

    /// The path as it is now, and the change from what was seen, if any.
    async fn settle(&mut self) -> Option<FsEvent> {
        let existed = self.exists;
        match std::fs::metadata(&self.path) {
            Ok(meta) if meta.is_dir() => {
                self.exists = true;
                self.watch = None;
                self.poll();
                let mtime = meta.modified().ok();
                let changed = self.folder_mtime.is_none() || self.folder_mtime != mtime;
                self.folder_mtime = mtime;
                match (existed, changed) {
                    (false, _) => Some(self.event(Kind::Create, true)),
                    (true, true) => Some(self.event(Kind::Update, true)),
                    (true, false) => None,
                }
            }
            Ok(_) => {
                self.exists = true;
                self.folder_mtime = None;
                self.poll_at = None;
                if self.watch.is_none() {
                    self.watch = watch_folder_of(&self.path).await;
                    if self.watch.is_none() {
                        self.poll();
                    }
                }
                let kind = if existed { Kind::Update } else { Kind::Create };
                Some(self.event(kind, false))
            }
            Err(_) => {
                self.exists = false;
                self.watch = None;
                self.poll();
                existed.then(|| self.event(Kind::Delete, false))
            }
        }
    }
}

#[cfg(test)]
mod tests;
