//! Watches a workspace's folder for the `fs:events` its clients ask for with `fs:watch`:
//! workspace-fs's `FsWatcherManager` (watch.ts, watch-event-coalescing.ts, throttled-worker.ts)
//! as host-service's filesystem manager sets it up. No search ignores: only `.git` and the
//! folders other tools keep their worktrees in are pruned, plus the nested repositories and the
//! folders git ignores whole, as found when the watch starts. One watch per folder, shared by
//! its subscribers.
//!
//! Step 6-4f-a: not yet on `/events` (6-4f-b). Still the original's alone: the recovery of a
//! deleted folder, the paced rescan after an overflow (one overflow event is sent at once here),
//! and the targeted watch of a single file (`fs:watch-file`).
#![allow(dead_code)] // 6-4f-b sends these to the `/events` clients.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use notify::event::{EventKind, ModifyKind};
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until};

use crate::node_path;

/// `debounceMs`: from the first event of a batch.
const DEBOUNCE: Duration = Duration::from_millis(75);
/// `MAX_WORK_CHUNK_SIZE`, `THROTTLE_DELAY_MS` and `MAX_BUFFERED_EVENTS`.
const CHUNK: usize = 500;
const CHUNK_EVERY: Duration = Duration::from_millis(200);
const MOST_BUFFERED: usize = 30_000;
/// `FILE_PATHS_MAX`: the files whose type is kept; folders are all kept.
const FILES_KEPT: usize = 10_000;
/// `NESTED_REPO_SCAN_DEADLINE_MS`, and `findNestedRepoRoots`'s caps.
const NESTED_SCAN_LIMIT: Duration = Duration::from_secs(3);
const NESTED_MOST_QUEUED: usize = 50_000;
const NESTED_MOST_ROOTS: usize = 5_000;
/// `listGitIgnoredDirs`'s `TIMEOUT_MS` and `MAX_IGNORED_DIRS`.
const IGNORED_LIMIT: Duration = Duration::from_secs(3);
const IGNORED_MOST: usize = 200;
/// `NESTED_REPO_SCAN_CONCURRENCY`.
const SCANS_AT_ONCE: usize = 4;
/// `WORKTREE_CONTAINER_NAMES`.
const CONTAINERS: [&str; 2] = [".worktrees", ".conductor"];

/// `FsWatchEvent["kind"]`, and `NativeWatchEvent["type"]` (create, update and delete only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Create,
    Update,
    Delete,
    Rename,
    Overflow,
}

/// `FsWatchEvent`, as `fs:events` carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FsEvent {
    pub kind: Kind,
    pub absolute_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_absolute_path: Option<String>,
    /// `None`: the type could not be read, and nothing was known of the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_directory: Option<bool>,
}

/// `NativeWatchEvent`: what the backend saw, before the type is read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Native {
    #[serde(rename = "type")]
    pub kind: Kind,
    pub path: String,
}

// ── Event algebra (watch-event-coalescing.ts) ────────────────────────

/// `coalesceWatchEvent`.
fn merge(current: Option<&Native>, next: &Native) -> Option<Native> {
    let Some(current) = current else {
        return Some(next.clone());
    };
    let update = || Native {
        kind: Kind::Update,
        path: next.path.clone(),
    };
    match (current.kind, next.kind) {
        (Kind::Create, Kind::Delete) => None,
        (Kind::Create, _) => Some(current.clone()),
        (Kind::Update, Kind::Delete) => Some(next.clone()),
        (Kind::Update, Kind::Create) => Some(update()),
        (Kind::Update, _) => Some(current.clone()),
        (_, Kind::Create) => Some(update()),
        _ => Some(next.clone()),
    }
}

/// `coalesceWatchEvents`: one event per path, in the order of a JavaScript `Map` (a path that
/// dropped out and came back goes last).
pub fn coalesce(events: &[Native]) -> Vec<Native> {
    let mut order: Vec<Option<Native>> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for event in events {
        let current = at.get(event.path.as_str()).copied();
        match merge(current.and_then(|i| order[i].as_ref()), event) {
            Some(next) => match current {
                Some(i) => order[i] = Some(next),
                None => {
                    at.insert(&event.path, order.len());
                    order.push(Some(next));
                }
            },
            None => {
                if let Some(i) = at.remove(event.path.as_str()) {
                    order[i] = None;
                }
            }
        }
    }
    order.into_iter().flatten().collect()
}

struct Candidate {
    index: usize,
    path: String,
    is_directory: Option<bool>,
}

/// `pairRenameCandidates`: pairs that are alone under one key, the parent folder first and then
/// the name; then the last delete and create when one of each is left with the same type.
fn pair(deletes: &[Candidate], creates: &[Candidate]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut used_deletes = HashSet::new();
    let mut used_creates = HashSet::new();
    let keys: [fn(&Candidate) -> String; 2] = [
        |c| {
            format!(
                "{}::parent::{}",
                kind_key(c),
                node_path::normalize(&node_path::dirname(&c.path))
            )
        },
        |c| format!("{}::basename::{}", kind_key(c), basename(&c.path)),
    ];
    for key in keys {
        let mut by_key: HashMap<String, (Vec<usize>, Vec<usize>)> = HashMap::new();
        for (n, c) in deletes.iter().enumerate() {
            if !used_deletes.contains(&c.index) {
                by_key.entry(key(c)).or_default().0.push(n);
            }
        }
        for (n, c) in creates.iter().enumerate() {
            if !used_creates.contains(&c.index) {
                by_key.entry(key(c)).or_default().1.push(n);
            }
        }
        for (d, c) in by_key.into_values() {
            if let ([d], [c]) = (d.as_slice(), c.as_slice()) {
                used_deletes.insert(deletes[*d].index);
                used_creates.insert(creates[*c].index);
                pairs.push((deletes[*d].index, creates[*c].index));
            }
        }
    }
    let left_deletes: Vec<_> = deletes
        .iter()
        .filter(|c| !used_deletes.contains(&c.index))
        .collect();
    let left_creates: Vec<_> = creates
        .iter()
        .filter(|c| !used_creates.contains(&c.index))
        .collect();
    if let ([d], [c]) = (left_deletes.as_slice(), left_creates.as_slice())
        && (d.is_directory == Some(true)) == (c.is_directory == Some(true))
    {
        pairs.push((d.index, c.index));
    }
    pairs
}

fn kind_key(candidate: &Candidate) -> &'static str {
    if candidate.is_directory == Some(true) {
        "dir"
    } else {
        "file"
    }
}

/// `path.basename` of an absolute path.
fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// `reconcileRenameEvents`: a delete and a create that pair up become one rename, where the
/// create was.
pub fn reconcile_renames(events: Vec<FsEvent>) -> Vec<FsEvent> {
    let candidates = |kind: Kind| -> Vec<Candidate> {
        events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == kind)
            .map(|(index, e)| Candidate {
                index,
                path: e.absolute_path.clone(),
                is_directory: e.is_directory,
            })
            .collect()
    };
    let (deletes, creates) = (candidates(Kind::Delete), candidates(Kind::Create));
    if deletes.is_empty() || creates.is_empty() {
        return events;
    }
    let pairs = pair(&deletes, &creates);
    if pairs.is_empty() {
        return events;
    }
    let by_create: HashMap<usize, usize> = pairs.iter().map(|&(d, c)| (c, d)).collect();
    let consumed: HashSet<usize> = pairs.iter().flat_map(|&(d, c)| [d, c]).collect();
    let old_paths: HashMap<usize, String> = pairs
        .iter()
        .map(|&(d, _)| (d, events[d].absolute_path.clone()))
        .collect();
    events
        .into_iter()
        .enumerate()
        .filter_map(|(index, event)| match by_create.get(&index) {
            Some(d) => Some(FsEvent {
                kind: Kind::Rename,
                old_absolute_path: old_paths.get(d).cloned(),
                ..event
            }),
            None if consumed.contains(&index) => None,
            None => Some(event),
        })
        .collect()
}

// ── Pruning ──────────────────────────────────────────────────────────

/// `isRelPathUnderPrunedDirs` without the search ignores (`useDefaultIgnores: false`): under
/// `.git`, another tool's worktree folder, or one of `prefixes`. The path itself is not looked
/// at, only the folders it is in.
pub fn is_rel_path_under_pruned_dirs(relative: &str, prefixes: &[String]) -> bool {
    let segments: Vec<&str> = relative.split('/').collect();
    let folders = &segments[..segments.len().saturating_sub(1)];
    for (i, segment) in folders.iter().enumerate() {
        if *segment == ".git" || CONTAINERS.contains(segment) {
            return true;
        }
        if *segment == ".claude" && segments.get(i + 1) == Some(&"worktrees") {
            return true;
        }
    }
    prefixes
        .iter()
        .any(|prefix| relative.starts_with(&format!("{prefix}/")))
}

/// `isSafeRelDir`.
fn is_safe_rel_dir(dir: &str) -> bool {
    !dir.is_empty() && !dir.starts_with('/') && !dir.split('/').any(|s| s == "..")
}

/// `findNestedRepoRoots`, breadth first: the folders under `root` with a `.git` entry, not
/// entered, as paths relative to `root`. The search's ignored folders and symbolic links are
/// not entered either.
fn nested_repositories(root: &Path) -> Vec<String> {
    let deadline = std::time::Instant::now() + NESTED_SCAN_LIMIT;
    let mut roots = Vec::new();
    let mut queue = VecDeque::from([root.to_path_buf()]);
    let mut queued = 1;
    while let Some(dir) = queue.pop_front() {
        if roots.len() >= NESTED_MOST_ROOTS || std::time::Instant::now() >= deadline {
            eprintln!(
                "[workspace-fs/watch] nested-repo scan hit cap — some nested repos may still be watched"
            );
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let entries: Vec<_> = entries.flatten().collect();
        if dir != root && entries.iter().any(|e| e.file_name() == ".git") {
            if let Ok(relative) = dir.strip_prefix(root) {
                roots.push(relative.to_string_lossy().into_owned());
            }
            continue;
        }
        for entry in entries {
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let name = entry.file_name();
            if !is_dir
                || name
                    .to_str()
                    .is_some_and(crate::procedures::is_search_ignored_dir)
            {
                continue;
            }
            if queued >= NESTED_MOST_QUEUED {
                break;
            }
            queued += 1;
            queue.push_back(entry.path());
        }
    }
    roots
}

/// `listGitIgnoredDirs`: the folders git ignores whole, relative to `root`.
async fn git_ignored_dirs(root: &str) -> Vec<String> {
    let args = [
        "--literal-pathspecs",
        "-C",
        root,
        "ls-files",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
        "-z",
    ];
    // `gitLaunch()`: this process's environment; a local listing needs no credentials.
    let run = crate::git_binary::command()
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(out)) = tokio::time::timeout(IGNORED_LIMIT, run).await else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter_map(|entry| entry.strip_suffix('/'))
        .take(IGNORED_MOST)
        .map(str::to_owned)
        .collect()
}

// ── Throttle (throttled-worker.ts) ───────────────────────────────────

/// `ThrottledWorker`: a first chunk at once, then one every `CHUNK_EVERY` while some wait. More
/// than `MOST_BUFFERED` waiting are refused.
#[derive(Default)]
struct Throttle {
    pending: VecDeque<FsEvent>,
    /// When the next chunk may go; `None` when one may go now.
    next_at: Option<Instant>,
}

impl Throttle {
    /// `work`: false when the events were dropped.
    fn work(&mut self, units: Vec<FsEvent>) -> bool {
        let over = match self.next_at {
            Some(_) => self.pending.len() + units.len() > MOST_BUFFERED,
            None => (self.pending.len() + units.len()).saturating_sub(CHUNK) > MOST_BUFFERED,
        };
        if over {
            return false;
        }
        self.pending.extend(units);
        true
    }

    /// The chunk due at `now`, if any; arms the next one while more wait.
    fn take(&mut self, now: Instant) -> Option<Vec<FsEvent>> {
        if self.pending.is_empty() {
            self.next_at = None;
            return None;
        }
        if self.next_at.is_some_and(|at| at > now) {
            return None;
        }
        let chunk: Vec<FsEvent> = self
            .pending
            .drain(..CHUNK.min(self.pending.len()))
            .collect();
        self.next_at = (!self.pending.is_empty()).then(|| now + CHUNK_EVERY);
        Some(chunk)
    }
}

// ── The watch of one folder ──────────────────────────────────────────

/// What the folder's watch knows of the paths it saw: their type, for the events that come after
/// they are gone.
#[derive(Default)]
struct Known {
    directories: HashSet<String>,
    /// Files by last use, for the oldest to go past `FILES_KEPT`.
    files: HashMap<String, u64>,
    by_use: BTreeMap<u64, String>,
    used: u64,
}

impl Known {
    fn forget(&mut self, path: &str) {
        self.directories.remove(path);
        if let Some(at) = self.files.remove(path) {
            self.by_use.remove(&at);
        }
    }

    fn file(&mut self, path: &str) {
        self.forget(path);
        if self.files.len() >= FILES_KEPT
            && let Some((_, oldest)) = self.by_use.pop_first()
        {
            self.files.remove(&oldest);
        }
        self.used += 1;
        self.files.insert(path.to_owned(), self.used);
        self.by_use.insert(self.used, path.to_owned());
    }

    fn directory(&mut self, path: &str) {
        self.forget(path);
        self.directories.insert(path.to_owned());
    }
}

/// What a stat said of a path at the flush.
#[derive(Clone, Copy)]
enum Found {
    Missing,
    Directory,
    Other,
    /// There, but its `stat` failed: a link to nothing.
    Unknown,
}

fn found(path: &str) -> Found {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Found::Directory,
        Ok(_) => Found::Other,
        Err(_) if std::fs::symlink_metadata(path).is_ok() => Found::Unknown,
        Err(_) => Found::Missing,
    }
}

/// A notify event as `NativeWatchEvent`s. FSEvents keeps a path's flags together, so the kind
/// is checked against the path as it is now, as @parcel/watcher checks it: a removed path that
/// is there again was made again; a renamed or changed one that is gone was deleted; a made one
/// this watch already knows was changed, as FSEvents keeps the made flag for a while.
fn natives(kind: &EventKind, path: String, now: Found, known: bool) -> Option<Native> {
    let there = !matches!(now, Found::Missing);
    let kind = match kind {
        EventKind::Access(_) => return None,
        EventKind::Create(_) if there && known => Kind::Update,
        EventKind::Create(_) => Kind::Create,
        EventKind::Remove(_) if there => Kind::Create,
        EventKind::Remove(_) => Kind::Delete,
        EventKind::Modify(ModifyKind::Name(_)) if there => Kind::Create,
        EventKind::Modify(ModifyKind::Name(_)) => Kind::Delete,
        _ if !there => Kind::Delete,
        _ => Kind::Update,
    };
    Some(Native { kind, path })
}

/// The folder as asked for, and as FSEvents reports it.
struct Paths {
    asked: String,
    real: String,
    pruned: Vec<String>,
}

impl Paths {
    /// A reported path in the asked-for form, NFC as `normalizeEvents` makes it. `None` outside
    /// the folder or under a pruned one.
    fn asked_form(&self, reported: &Path) -> Option<String> {
        let reported = reported.to_str()?;
        let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(reported);
        let inside = nfc.strip_prefix(self.real.as_str())?;
        if !(inside.is_empty() || inside.starts_with('/')) {
            return None;
        }
        let relative = inside.trim_start_matches('/');
        if is_rel_path_under_pruned_dirs(relative, &self.pruned) {
            return None;
        }
        Some(if relative.is_empty() {
            self.asked.clone()
        } else {
            node_path::join(&[&self.asked, relative])
        })
    }
}

/// Subscribers of one folder.
struct Listeners {
    next: u64,
    senders: HashMap<u64, mpsc::UnboundedSender<Vec<FsEvent>>>,
}

struct Root {
    path: String,
    listeners: Mutex<Listeners>,
    /// `None` while starting; then whether it could.
    started: watch::Receiver<Option<Result<(), String>>>,
    task: tokio::task::AbortHandle,
}

impl Root {
    fn listeners(&self) -> MutexGuard<'_, Listeners> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, events: &[FsEvent]) {
        if events.is_empty() {
            return;
        }
        self.listeners()
            .senders
            .retain(|_, tx| tx.send(events.to_vec()).is_ok());
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Every folder watched here.
pub struct Watches {
    roots: Mutex<HashMap<String, Weak<Root>>>,
    scans: Arc<tokio::sync::Semaphore>,
}

/// One subscriber's batches, until it is dropped.
pub struct Subscription {
    pub events: mpsc::UnboundedReceiver<Vec<FsEvent>>,
    root: Arc<Root>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.root.listeners().senders.remove(&self.id);
    }
}

impl Watches {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            roots: Mutex::default(),
            scans: Arc::new(tokio::sync::Semaphore::new(SCANS_AT_ONCE)),
        })
    }

    /// `FsWatcherManager.subscribe`: the batches for the folder at `path`. The first subscriber
    /// starts the watch; who subscribed while it started gets one overflow event. `Err` is the
    /// original's message.
    pub async fn subscribe(&self, path: &str) -> Result<Subscription, String> {
        // `normalizeAbsolutePath`; the callers send absolute paths.
        let path = node_path::resolve(&[path]).unwrap_or_else(|| node_path::normalize(path));
        let root = {
            let mut roots = self.roots.lock().unwrap_or_else(PoisonError::into_inner);
            roots.retain(|_, root| root.strong_count() > 0);
            match roots.get(&path).and_then(Weak::upgrade) {
                Some(root) => root,
                None => {
                    let root = start(path.clone(), self.scans.clone());
                    roots.insert(path.clone(), Arc::downgrade(&root));
                    root
                }
            }
        };
        let (tx, events) = mpsc::unbounded_channel();
        let id = {
            let mut listeners = root.listeners();
            listeners.next += 1;
            let id = listeners.next;
            listeners.senders.insert(id, tx);
            id
        };
        let subscription = Subscription { events, root, id };
        let mut started = subscription.root.started.clone();
        let outcome = started
            .wait_for(Option::is_some)
            .await
            .map_err(|_| "Failed to start filesystem watcher".to_owned())?
            .clone();
        match outcome {
            Some(Err(message)) => {
                let mut roots = self.roots.lock().unwrap_or_else(PoisonError::into_inner);
                if roots
                    .get(&path)
                    .is_some_and(|r| r.ptr_eq(&Arc::downgrade(&subscription.root)))
                {
                    roots.remove(&path);
                }
                Err(message)
            }
            _ => Ok(subscription),
        }
    }
}

fn start(path: String, scans: Arc<tokio::sync::Semaphore>) -> Arc<Root> {
    let (started_tx, started) = watch::channel(None);
    Arc::new_cyclic(|weak: &Weak<Root>| {
        let task = tokio::spawn(run(weak.clone(), path.clone(), scans, started_tx));
        Root {
            path,
            listeners: Mutex::new(Listeners {
                next: 0,
                senders: HashMap::new(),
            }),
            started,
            task: task.abort_handle(),
        }
    })
}

/// Stopping a watcher waits for its thread, so not on one that serves calls.
struct Stopping(Option<notify::RecommendedWatcher>);

impl Drop for Stopping {
    fn drop(&mut self) {
        let watcher = self.0.take();
        tokio::task::spawn_blocking(move || drop(watcher));
    }
}

/// `createWatcher`'s check of the folder; the message is the original's.
fn check_folder(path: &str) -> Result<(), String> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "Cannot watch path: path is not a directory: {path}"
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(20) => {
            Err(format!("Cannot watch path: path does not exist: {path}"))
        }
        Err(e) => Err(e.to_string()),
    }
}

type Raw = notify::Result<notify::Event>;

async fn attach(
    path: &str,
    scans: &tokio::sync::Semaphore,
) -> Result<(Paths, Stopping, mpsc::UnboundedReceiver<Raw>), String> {
    check_folder(path)?;
    let real = std::fs::canonicalize(path)
        .map_err(|e| format!("Cannot watch path: failed to resolve real path: {path} ({e})"))?;
    let real_text = real.to_string_lossy().into_owned();
    let nested = {
        let _place = scans.acquire().await.map_err(|e| e.to_string())?;
        let at = real.clone();
        tokio::task::spawn_blocking(move || nested_repositories(&at))
            .await
            .unwrap_or_default()
    };
    let ignored = git_ignored_dirs(&real_text).await;
    let pruned = nested
        .into_iter()
        .chain(ignored)
        .filter(|dir| is_safe_rel_dir(dir))
        .collect();
    let (tx, rx) = mpsc::unbounded_channel();
    let watcher = tokio::task::spawn_blocking(move || {
        let mut watcher = notify::recommended_watcher(move |event: Raw| {
            let _ = tx.send(event);
        })?;
        watcher.watch(&real, RecursiveMode::Recursive)?;
        notify::Result::Ok(watcher)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    let paths = Paths {
        asked: path.to_owned(),
        real: nfc.normalize(&real_text).into_owned(),
        pruned,
    };
    Ok((paths, Stopping(Some(watcher)), rx))
}

async fn run(
    root: Weak<Root>,
    path: String,
    scans: Arc<tokio::sync::Semaphore>,
    started: watch::Sender<Option<Result<(), String>>>,
) {
    let (paths, _watcher, mut raw) = match attach(&path, &scans).await {
        Ok(attached) => attached,
        Err(message) => {
            let _ = started.send(Some(Err(message)));
            return;
        }
    };
    let overflow = FsEvent {
        kind: Kind::Overflow,
        absolute_path: path.clone(),
        old_absolute_path: None,
        is_directory: Some(true),
    };
    let Some(shared) = root.upgrade() else {
        return;
    };
    let _ = started.send(Some(Ok(())));
    shared.send(std::slice::from_ref(&overflow));
    drop(shared);

    let mut pending: Vec<(EventKind, String)> = Vec::new();
    let mut flush_at: Option<Instant> = None;
    let mut throttle = Throttle::default();
    let mut known = Known::default();
    loop {
        let wake = [
            flush_at,
            throttle.next_at.filter(|_| !throttle.pending.is_empty()),
        ]
        .into_iter()
        .flatten()
        .min();
        tokio::select! {
            event = raw.recv() => {
                let Some(event) = event else { return };
                match event {
                    Ok(event) if event.need_rescan() => {
                        if let Some(shared) = root.upgrade() {
                            shared.send(std::slice::from_ref(&overflow));
                        }
                    }
                    Ok(event) => {
                        for reported in &event.paths {
                            if let Some(asked) = paths.asked_form(reported) {
                                pending.push((event.kind, asked));
                            }
                        }
                        if !pending.is_empty() && flush_at.is_none() {
                            flush_at = Some(Instant::now() + DEBOUNCE);
                        }
                    }
                    Err(error) => eprintln!("[workspace-fs/watch] Watcher error: {path}: {error}"),
                }
            }
            () = async {
                match wake {
                    Some(at) => sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
        let now = Instant::now();
        if flush_at.is_some_and(|at| at <= now) {
            flush_at = None;
            let batch = std::mem::take(&mut pending);
            let (events, known_after) = tokio::task::spawn_blocking(move || {
                let events = flush(&batch, &mut known);
                (events, known)
            })
            .await
            .unwrap_or_default();
            known = known_after;
            if !events.is_empty() && !throttle.work(events) {
                eprintln!("[workspace-fs/watch] throttler buffer full — dropping events: {path}");
            }
        }
        if let Some(chunk) = throttle.take(now) {
            let Some(shared) = root.upgrade() else { return };
            shared.send(&chunk);
        }
    }
}

/// `flushPendingEvents`: the batch coalesced per path, its types read, and renames paired.
fn flush(batch: &[(EventKind, String)], known: &mut Known) -> Vec<FsEvent> {
    let mut seen: HashMap<&str, Found> = HashMap::new();
    let natives: Vec<Native> = batch
        .iter()
        .filter_map(|(kind, path)| {
            let now = *seen.entry(path.as_str()).or_insert_with(|| found(path));
            let was_known = known.directories.contains(path) || known.files.contains_key(path);
            natives(kind, path.clone(), now, was_known)
        })
        .collect();
    let events = coalesce(&natives)
        .into_iter()
        .map(|native| {
            let now = seen
                .get(native.path.as_str())
                .copied()
                .unwrap_or(Found::Missing);
            normalize_event(native, now, known)
        })
        .collect();
    reconcile_renames(events)
}

/// `normalizeEvent`: the type from the stat, else from what was known of the path.
fn normalize_event(native: Native, now: Found, known: &mut Known) -> FsEvent {
    let path = native.path;
    let was_directory = known.directories.contains(&path);
    let is_directory = if native.kind == Kind::Delete {
        known.forget(&path);
        Some(was_directory)
    } else {
        match now {
            Found::Directory => {
                known.directory(&path);
                Some(true)
            }
            Found::Other => {
                known.file(&path);
                Some(false)
            }
            Found::Missing | Found::Unknown if was_directory => Some(true),
            Found::Missing | Found::Unknown if known.files.contains_key(&path) => Some(false),
            Found::Missing | Found::Unknown => None,
        }
    };
    FsEvent {
        kind: native.kind,
        absolute_path: path,
        old_absolute_path: None,
        is_directory,
    }
}

#[cfg(test)]
mod tests;
