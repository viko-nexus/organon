//! Watches a workspace's folder for the `fs:events` its clients ask for with `fs:watch`:
//! workspace-fs's `FsWatcherManager` (watch.ts, watch-event-coalescing.ts, throttled-worker.ts)
//! as host-service's filesystem manager sets it up. No search ignores: only `.git` and the
//! folders other tools keep their worktrees in are pruned, plus the nested repositories and the
//! folders git ignores whole, as found when the watch starts. One watch per folder, shared by
//! its subscribers.
//!
//! A deleted folder is watched again when it comes back, and an overflow is answered by one
//! paced overflow event. Not yet on `/events` (6-4f-b), and still the original's alone: the
//! targeted watch of a single file (`fs:watch-file`) and `refreshIgnores`, which only Node's
//! git watcher calls.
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
/// `recoveryPollMs`, `PROBE_PREFIX` and `PROBE_TIMEOUT_MS`.
const RECOVERY_POLL: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(2)
};
const PROBE_PREFIX: &str = ".organon-watcher-probe-";
const PROBE_LIMIT: Duration = Duration::from_secs(4);
/// `OVERFLOW_RESCAN_INITIAL_MS`, `OVERFLOW_RESCAN_MAX_MS` and `OVERFLOW_BACKOFF_RESET_MS`.
const RESCAN_FIRST: Duration = Duration::from_secs(5);
const RESCAN_MOST: Duration = Duration::from_secs(60);
const RESCAN_RESET: Duration = Duration::from_secs(120);
/// `scheduleOverflowRootCheck`: after an overflow, whether the folder is still there, once a
/// second five times.
const ROOT_CHECKS: u8 = 5;
const ROOT_CHECK_EVERY: Duration = Duration::from_secs(1);

/// `FsWatchEvent["kind"]`.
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

/// `normalizeAbsolutePath`; the callers send absolute paths.
fn absolute(path: &str) -> String {
    node_path::resolve(&[path]).unwrap_or_else(|| node_path::normalize(path))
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
        // @parcel/watcher's `<dir>/**` ignores match the folder itself too.
        if is_rel_path_under_pruned_dirs(&format!("{relative}/_"), &self.pruned) {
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
    /// The pruned folders while the watch is attached; `None` while not.
    pruned: Mutex<Option<Vec<String>>>,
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

    fn set_pruned(&self, pruned: Option<Vec<String>>) {
        *self.pruned.lock().unwrap_or_else(PoisonError::into_inner) = pruned;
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
        let path = absolute(path);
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

    /// `isPathPruned`: whether the watch of `root` sends nothing for `path`, so that a file there
    /// needs a watch of its own. True also when no watch of `root` is attached, and for paths
    /// that are not inside it.
    pub fn is_path_pruned(&self, root: &str, path: &str) -> bool {
        let root = absolute(root);
        let watch = {
            let roots = self.roots.lock().unwrap_or_else(PoisonError::into_inner);
            roots.get(&root).and_then(Weak::upgrade)
        };
        let Some(watch) = watch else {
            return true;
        };
        let pruned = watch.pruned.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(pruned) = pruned.as_ref() else {
            return true;
        };
        let path = absolute(path);
        match path.strip_prefix(&root).and_then(|p| p.strip_prefix('/')) {
            Some(relative) if !relative.is_empty() && !relative.starts_with("..") => {
                is_rel_path_under_pruned_dirs(relative, pruned)
            }
            _ => true,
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
            pruned: Mutex::new(None),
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

/// The watch's hold on the folder; dropped while the folder is gone.
struct Live {
    paths: Paths,
    raw: mpsc::UnboundedReceiver<Raw>,
    _watcher: Stopping,
}

async fn attach(path: &str, scans: &tokio::sync::Semaphore) -> Result<Live, String> {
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
    Ok(Live {
        paths,
        raw: rx,
        _watcher: Stopping(Some(watcher)),
    })
}

fn overflow(path: &str) -> FsEvent {
    FsEvent {
        kind: Kind::Overflow,
        absolute_path: path.to_owned(),
        old_absolute_path: None,
        is_directory: Some(true),
    }
}

async fn run(
    root: Weak<Root>,
    path: String,
    scans: Arc<tokio::sync::Semaphore>,
    started: watch::Sender<Option<Result<(), String>>>,
) {
    let live = match attach(&path, &scans).await {
        Ok(live) => live,
        Err(message) => {
            let _ = started.send(Some(Err(message)));
            return;
        }
    };
    let Some(shared) = root.upgrade() else {
        return;
    };
    shared.set_pruned(Some(live.paths.pruned.clone()));
    let _ = started.send(Some(Ok(())));
    shared.send(&[overflow(&path)]);
    drop(shared);
    let mut run = Run {
        root,
        path,
        scans,
        live: Some(live),
        generation: 1,
        pending: Vec::new(),
        flush_at: None,
        throttle: Throttle::default(),
        known: Known::default(),
        rescan: Rescan::default(),
        root_checks: None,
        recover_at: None,
        probe: None,
    };
    while run.step().await {}
}

/// `scheduleOverflowRescan` and `performOverflowRescan`: one overflow event a window after the
/// last overflow, and at least one per `RESCAN_MOST` while they keep coming. The window doubles
/// per event up to `RESCAN_MOST`, and is reset after `RESCAN_RESET` without one.
#[derive(Default)]
struct Rescan {
    at: Option<Instant>,
    deadline: Option<Instant>,
    window: Duration,
    last: Option<Instant>,
}

impl Rescan {
    fn overflowed(&mut self, now: Instant) {
        if self.last.is_none_or(|last| now - last >= RESCAN_RESET) {
            self.window = RESCAN_FIRST;
        }
        self.last = Some(now);
        if self.at.is_none() {
            self.arm(now);
        }
    }

    fn arm(&mut self, now: Instant) {
        let deadline = now + RESCAN_MOST;
        self.deadline = Some(deadline);
        self.at = Some((now + self.window).min(deadline));
    }

    /// Whether the overflow event is due at `now`.
    fn fire(&mut self, now: Instant) -> bool {
        let (Some(at), Some(last), Some(deadline)) = (self.at, self.last, self.deadline) else {
            return false;
        };
        if at > now {
            return false;
        }
        let window = self.window;
        if now < last + window && now < deadline {
            self.at = Some((last + window).min(deadline));
            return false;
        }
        self.window = (window * 2).min(RESCAN_MOST);
        self.at = None;
        // Sent at the deadline while overflows still come: one more after they stop.
        if now - last < window {
            self.arm(now);
        }
        true
    }
}

/// What the watch of one folder holds between events.
struct Run {
    root: Weak<Root>,
    path: String,
    scans: Arc<tokio::sync::Semaphore>,
    live: Option<Live>,
    /// Names the probe file of each attach.
    generation: u64,
    pending: Vec<(EventKind, String)>,
    flush_at: Option<Instant>,
    throttle: Throttle,
    known: Known,
    rescan: Rescan,
    /// Checks left, and when the next one is.
    root_checks: Option<(u8, Instant)>,
    recover_at: Option<Instant>,
    /// While a new attach waits to see its probe: the probe file, and when to give up.
    probe: Option<(String, Instant)>,
}

impl Drop for Run {
    /// The last subscriber can leave while a probe waits: it must not stay in the folder.
    fn drop(&mut self) {
        if let Some((probe, _)) = self.probe.take() {
            let _ = std::fs::remove_file(probe);
        }
    }
}

async fn next_raw(live: &mut Option<Live>) -> Option<Raw> {
    match live {
        Some(live) => live.raw.recv().await,
        None => std::future::pending().await,
    }
}

impl Run {
    /// One event or timer; false once no one subscribes.
    async fn step(&mut self) -> bool {
        let wake = [
            self.flush_at,
            self.throttle
                .next_at
                .filter(|_| !self.throttle.pending.is_empty()),
            self.rescan.at,
            self.root_checks.map(|(_, at)| at),
            self.recover_at,
            self.probe.as_ref().map(|(_, at)| *at),
        ]
        .into_iter()
        .flatten()
        .min();
        let raw = tokio::select! {
            raw = next_raw(&mut self.live) => raw,
            () = async {
                match wake {
                    Some(at) => sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => None,
        };
        if let Some(raw) = raw {
            self.see(raw);
        }
        let now = Instant::now();
        if self.flush_at.is_some_and(|at| at <= now) {
            self.flush().await;
        }
        if self.rescan.fire(now) {
            eprintln!(
                "[workspace-fs/watch] FSEvents overflow rescan: {}",
                self.path
            );
            self.send(&[overflow(&self.path)]);
        }
        if let Some((left, at)) = self.root_checks
            && at <= now
        {
            self.root_checks = (left > 1).then(|| (left - 1, now + ROOT_CHECK_EVERY));
            if std::fs::metadata(&self.path).is_err() {
                self.root_checks = None;
                self.suspend(now);
            }
        }
        if let Some((probe, at)) = &self.probe
            && *at <= now
        {
            let _ = std::fs::remove_file(probe);
            self.probe = None;
            self.live = None;
            self.recover_at = Some(now + RECOVERY_POLL);
        }
        if self.recover_at.is_some_and(|at| at <= now) {
            self.recover_at = None;
            self.recover().await;
        }
        if let Some(chunk) = self.throttle.take(Instant::now()) {
            self.send(&chunk);
        }
        self.root.strong_count() > 0
    }

    fn send(&self, events: &[FsEvent]) {
        if let Some(root) = self.root.upgrade() {
            root.send(events);
        }
    }

    fn see(&mut self, raw: Raw) {
        let now = Instant::now();
        let event = match raw {
            Ok(event) => event,
            Err(error) => {
                eprintln!("[workspace-fs/watch] Watcher error: {}: {error}", self.path);
                return;
            }
        };
        if event.need_rescan() {
            if self.rescan.at.is_none() {
                eprintln!(
                    "[workspace-fs/watch] FSEvents overflow — rescan scheduled: {}",
                    self.path
                );
            }
            self.rescan.overflowed(now);
            // The events lost may have held the folder's own deletion.
            let at = self
                .root_checks
                .map_or(now + ROOT_CHECK_EVERY, |(_, at)| at);
            self.root_checks = Some((ROOT_CHECKS, at));
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        let mut probe_seen = false;
        for reported in &event.paths {
            if basename(&reported.to_string_lossy()).starts_with(PROBE_PREFIX) {
                probe_seen = true;
            } else if let Some(asked) = live.paths.asked_form(reported) {
                self.pending.push((event.kind, asked));
            }
        }
        if !self.pending.is_empty() && self.flush_at.is_none() {
            self.flush_at = Some(now + DEBOUNCE);
        }
        if probe_seen {
            self.resume();
        }
    }

    async fn flush(&mut self) {
        self.flush_at = None;
        let batch = std::mem::take(&mut self.pending);
        let mut known = std::mem::take(&mut self.known);
        let (events, known) = tokio::task::spawn_blocking(move || {
            let events = flush(&batch, &mut known);
            (events, known)
        })
        .await
        .unwrap_or_default();
        self.known = known;
        // Before the events go out: a subscriber may make the folder again at once.
        let gone = events.iter().any(|e| {
            (e.kind == Kind::Delete && e.absolute_path == self.path)
                || (e.kind == Kind::Rename && e.old_absolute_path.as_ref() == Some(&self.path))
        });
        if gone {
            self.suspend(Instant::now());
        }
        if !events.is_empty() && !self.throttle.work(events) {
            eprintln!(
                "[workspace-fs/watch] throttler buffer full — dropping events: {}",
                self.path
            );
        }
    }

    /// `suspendForRecovery`: the folder is gone, and FSEvents follows the old one; let go and
    /// look for it again every `RECOVERY_POLL`.
    fn suspend(&mut self, now: Instant) {
        if self.live.is_none() {
            return;
        }
        eprintln!(
            "[workspace-fs/watch] watch root deleted — polling for recreation: {}",
            self.path
        );
        self.live = None;
        if let Some((probe, _)) = self.probe.take() {
            let _ = std::fs::remove_file(probe);
        }
        self.pending.clear();
        self.flush_at = None;
        self.root_checks = None;
        self.rescan.at = None;
        if let Some(root) = self.root.upgrade() {
            root.set_pruned(None);
        }
        self.recover_at = Some(now + RECOVERY_POLL);
    }

    /// `tryRecover`: attach again once the folder is back, and write a probe file, as a new
    /// stream can miss what happens just after it starts.
    async fn recover(&mut self) {
        let is_folder = std::fs::metadata(&self.path).is_ok_and(|meta| meta.is_dir());
        let live = match is_folder {
            true => attach(&self.path, &self.scans).await.ok(),
            false => None,
        };
        let Some(live) = live else {
            self.recover_at = Some(Instant::now() + RECOVERY_POLL);
            return;
        };
        self.generation += 1;
        let probe = node_path::join(&[&self.path, &format!("{PROBE_PREFIX}{}", self.generation)]);
        if std::fs::write(&probe, "").is_err() {
            self.recover_at = Some(Instant::now() + RECOVERY_POLL);
            return;
        }
        self.live = Some(live);
        self.probe = Some((probe, Instant::now() + PROBE_LIMIT));
    }

    /// The new attach saw its probe: what was known of the old folder goes, and the subscribers
    /// get one create event of the folder.
    fn resume(&mut self) {
        let (Some((probe, _)), Some(live)) = (self.probe.take(), &self.live) else {
            return;
        };
        let _ = std::fs::remove_file(probe);
        self.known = Known::default();
        let Some(root) = self.root.upgrade() else {
            return;
        };
        root.set_pruned(Some(live.paths.pruned.clone()));
        eprintln!(
            "[workspace-fs/watch] watch root recreated — resumed: {}",
            self.path
        );
        root.send(&[FsEvent {
            kind: Kind::Create,
            absolute_path: self.path.clone(),
            old_absolute_path: None,
            is_directory: Some(true),
        }]);
    }
}

/// What a path saw in a batch.
#[derive(Default, Clone, Copy)]
struct Saw {
    renamed: bool,
    made_or_removed: bool,
    changed: bool,
}

/// `flushPendingEvents`: one event per path, its type read, and renames paired. The kind comes
/// from all the path saw in the batch and whether it is there now, as @parcel/watcher reads an
/// FSEvents event's flags: gone is a delete, renamed in is a create, made or removed and there
/// is a create unless this watch knew the path (then a change), and else a change.
fn flush(batch: &[(EventKind, String)], known: &mut Known) -> Vec<FsEvent> {
    let mut order: Vec<&str> = Vec::new();
    let mut saw: HashMap<&str, Saw> = HashMap::new();
    for (kind, path) in batch {
        if matches!(kind, EventKind::Access(_)) {
            continue;
        }
        let entry = saw.entry(path).or_insert_with(|| {
            order.push(path);
            Saw::default()
        });
        match kind {
            EventKind::Modify(ModifyKind::Name(_)) => entry.renamed = true,
            EventKind::Create(_) | EventKind::Remove(_) => entry.made_or_removed = true,
            _ => entry.changed = true,
        }
    }
    let events = order
        .into_iter()
        .map(|path| {
            let seen = saw[path];
            let now = found(path);
            let was_known = known.directories.contains(path) || known.files.contains_key(path);
            let kind = match now {
                Found::Missing => Kind::Delete,
                _ if seen.renamed => Kind::Create,
                _ if seen.made_or_removed && !was_known => Kind::Create,
                _ => Kind::Update,
            };
            normalize_event(kind, path.to_owned(), now, known)
        })
        .collect();
    reconcile_renames(events)
}

/// `normalizeEvent`: the type from the stat, else from what was known of the path.
fn normalize_event(kind: Kind, path: String, now: Found, known: &mut Known) -> FsEvent {
    let was_directory = known.directories.contains(&path);
    let is_directory = if kind == Kind::Delete {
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
        kind,
        absolute_path: path,
        old_absolute_path: None,
        is_directory,
    }
}

#[cfg(test)]
mod tests;
