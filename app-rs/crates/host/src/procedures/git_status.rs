//! `git.getStatus` and `git.getDiffStatsByWorkspaces` (git/utils/git-status.ts, phase 13 wave 6):
//! the branch, its base and every changed file, for the Changes tab and the sidebar's numbers.
//!
//! While the git watcher looks at a workspace its last answer is kept (`cache`), and only the files
//! that changed are read again (git-status-partial.ts). Any other read walks the worktree in full.
//! Readers of one workspace share a walk, and few walks run at once.
//!
//! The base branch's remote ref is fetched in the background, at most every five minutes, and the
//! workspaces that compared with the old one are told through the bridge.

mod cache;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, Semaphore};

use cache::{CACHE, Plan};
pub(crate) use cache::{attach, record};

use super::git::{
    Base, ChangedFile, Field, Numstat, StatusFile, base_comparison, file_status, files_json,
    git_worktree, optional_string, parse_name_status, parse_numstat, parse_status, worktree,
    zod_refusal,
};
use super::git_write::run;
use super::workspace::input_string;
use super::{Answer, Ctx};
use crate::bridge::{Bridge, Message};
use crate::git_env::Env;
use crate::js;
use crate::trpc::{Call, Output};

/// `MAX_UNTRACKED_STAT_FILES`: with more untracked files, none is counted.
const MAX_UNTRACKED_STAT_FILES: usize = 5_000;
/// `MAX_UNTRACKED_LINE_COUNT_SIZE`.
const MAX_LINE_COUNT_SIZE: u64 = 1024 * 1024;
/// `BINARY_SNIFF_BYTES`.
const SNIFF_BYTES: usize = 8192;
/// `MAX_DIFF_STATS_BATCH`.
const MAX_DIFF_STATS_BATCH: usize = 500;
const DIFF_STATS_CONCURRENCY: usize = 4;
/// `BASE_REF_FETCH_TTL_MS`; a failed fetch uses it up too.
const FETCH_EVERY: Duration = Duration::from_secs(5 * 60);
/// The worker pool's limit for one walk: git that hangs is stopped, and its place is free again.
const WALK_LIMIT: Duration = Duration::from_secs(15);
const FETCH_LIMIT: Duration = Duration::from_secs(30);
/// `BINARY_MEDIA_EXTENSIONS` (media-files.ts).
const MEDIA: [&str; 21] = [
    "bmp", "gif", "ico", "jpeg", "jpg", "png", "tif", "tiff", "webp", "3g2", "3gp", "avi", "m4v",
    "mkv", "mov", "mp4", "mpeg", "mpg", "ogv", "webm", "wmv",
];

#[derive(Clone, Default)]
struct Branch {
    name: String,
    is_head: bool,
    upstream: Option<String>,
    ahead: i64,
    behind: i64,
    hash: String,
    date: String,
}

impl Branch {
    fn json(&self) -> Value {
        json!({
            "name": self.name,
            "isHead": self.is_head,
            "upstream": self.upstream,
            "aheadCount": self.ahead,
            "behindCount": self.behind,
            "lastCommitHash": self.hash,
            "lastCommitDate": self.date,
        })
    }
}

#[derive(Clone, Default)]
struct Snapshot {
    current: Branch,
    default: Branch,
    against_base: Vec<ChangedFile>,
    staged: Vec<ChangedFile>,
    unstaged: Vec<ChangedFile>,
    ignored: Vec<String>,
}

/// `buildBranch`.
async fn branch(env: &Env, root: &str, name: &str, is_head: bool, base: Option<&str>) -> Branch {
    let config = |key: &str| {
        let key = format!("branch.{name}.{key}");
        async move { run(env, root, &["config", &key]).await.unwrap_or_default() }
    };
    let (remote, merge) = (config("remote").await, config("merge").await);
    let (remote, merge) = (js::trim(&remote), js::trim(&merge));
    let mut branch = Branch {
        name: name.to_owned(),
        is_head,
        upstream: (!remote.is_empty() && !merge.is_empty())
            .then(|| format!("{remote}/{}", merge.replacen("refs/heads/", "", 1))),
        ahead: 0,
        behind: 0,
        hash: String::new(),
        date: String::new(),
    };
    if let Some(base) = base {
        let range = format!("{base}...{name}");
        let args = ["rev-list", "--left-right", "--count", &range];
        if let Ok(counts) = run(env, root, &args).await {
            let mut counts = js::trim(&counts)
                .split('\t')
                .map(|n| n.parse().unwrap_or(0));
            branch.behind = counts.next().unwrap_or(0);
            branch.ahead = counts.next().unwrap_or(0);
        }
    }
    if let Ok(log) = run(env, root, &["log", "-1", "--format=%H\t%aI", name]).await {
        let mut fields = js::trim(&log).split('\t').map(str::to_owned);
        branch.hash = fields.next().unwrap_or_default();
        branch.date = fields.next().unwrap_or_default();
    }
    branch
}

/// `getChangedFilesForDiff`: nothing when git fails.
async fn changed_files(env: &Env, root: &str, range: &str) -> Vec<ChangedFile> {
    let names = ["diff", "--name-status", "-z", range];
    let numbers = ["diff", "--numstat", "-z", range];
    let (names, numbers) = tokio::join!(run(env, root, &names), run(env, root, &numbers));
    let (Ok(names), Ok(numbers)) = (names, numbers) else {
        return Vec::new();
    };
    let numstat = parse_numstat(&numbers);
    parse_name_status(&names)
        .into_iter()
        .filter(|(_, path, _)| !path.is_empty())
        .map(|(status, path, old)| tracked(&numstat, path, old, &status))
        .collect()
}

fn tracked(
    numstat: &HashMap<String, Numstat>,
    path: String,
    old: Option<String>,
    status: &str,
) -> ChangedFile {
    ChangedFile::new(numstat.get(&path), path, old, file_status(status))
}

/// `isBinaryMediaFile`.
fn is_media(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && MEDIA.contains(&extension.to_lowercase().as_str())
    })
}

/// What `countUntrackedFileLines` finds for one file: lines, or that it is binary. `None` leaves
/// the file without numbers.
fn count_lines(root: &Path, real_root: &Path, path: &str) -> Option<(i64, bool)> {
    use std::io::Read;
    let real = std::fs::canonicalize(root.join(path)).ok()?;
    let size = std::fs::metadata(&real)
        .ok()
        .filter(|m| real.starts_with(real_root) && m.is_file())?
        .len();
    if is_media(path) {
        return Some((0, true));
    }
    let mut file = std::fs::File::open(&real).ok()?;
    let mut bytes = Vec::new();
    let sniffed = file
        .by_ref()
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut bytes);
    if sniffed.ok()? > 0 && bytes.contains(&0) {
        return Some((0, true));
    }
    if size > MAX_LINE_COUNT_SIZE {
        return None;
    }
    // A file that grows while it is read stops counting here rather than filling memory.
    file.take(MAX_LINE_COUNT_SIZE)
        .read_to_end(&mut bytes)
        .ok()?;
    let newlines = bytes.iter().filter(|b| **b == b'\n').count();
    let open_line = bytes.last().is_some_and(|b| *b != b'\n');
    Some((i64::try_from(newlines).ok()? + i64::from(open_line), false))
}

/// `expandUntrackedDirectories`: the files of each `dir/` entry git status collapsed.
async fn expand(env: &Env, root: &str, entries: &[&str]) -> HashMap<String, Vec<String>> {
    let dirs: Vec<&str> = entries
        .iter()
        .copied()
        .filter(|e| e.ends_with('/'))
        .collect();
    let mut expanded: HashMap<String, Vec<String>> = HashMap::new();
    if dirs.is_empty() {
        return expanded;
    }
    let specs: Vec<String> = dirs.iter().map(|dir| format!(":(literal){dir}")).collect();
    let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
    args.extend(specs.iter().map(String::as_str));
    let raw = run(env, root, &args).await.unwrap_or_default();
    let dirs: HashSet<&str> = dirs.into_iter().collect();
    for path in raw.split('\0').filter(|path| !path.is_empty()) {
        let mut folders = path.match_indices('/').map(|(at, _)| &path[..=at]);
        if let Some(dir) = folders.find(|folder| dirs.contains(folder)) {
            expanded
                .entry(dir.to_owned())
                .or_default()
                .push(path.to_owned());
        }
    }
    expanded
}

/// `detectUnstagedRenames`: git's own rename detection over a copy of the index in which the
/// untracked files are marked as meant to be added. The real index is not touched.
async fn renames(env: &Env, root: &str, untracked: &[String]) -> Option<Vec<ChangedFile>> {
    let index = run(env, root, &["rev-parse", "--git-path", "index"])
        .await
        .ok()?;
    let index = js::trim(&index);
    if index.is_empty() {
        return None;
    }
    let folder = tempfile::Builder::new()
        .prefix("organon-renames-")
        .tempdir()
        .ok()?;
    let copy = folder.path().join("index");
    crate::git::copy_index(&Path::new(root).join(index), &copy).ok()?;
    let mut env: Env = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    env.insert("GIT_INDEX_FILE".into(), copy.to_str()?.to_owned());
    let specs: Vec<String> = untracked
        .iter()
        .map(|path| format!(":(literal){path}"))
        .collect();
    let mut add = vec!["add", "--intent-to-add", "--"];
    add.extend(specs.iter().map(String::as_str));
    run(&env, root, &add).await.ok()?;
    let names = ["diff", "--name-status", "-z", "-M"];
    let numbers = ["diff", "--numstat", "-z", "-M"];
    let (names, numbers) = tokio::join!(run(&env, root, &names), run(&env, root, &numbers));
    let numstat = parse_numstat(&numbers.ok()?);
    let untracked: HashSet<&String> = untracked.iter().collect();
    let renamed = parse_name_status(&names.ok()?)
        .into_iter()
        .filter(|(status, path, old)| {
            status == "R" && untracked.contains(path) && old.as_ref().is_some_and(|o| !o.is_empty())
        })
        .map(|(status, path, old)| tracked(&numstat, path, old, &status))
        .collect();
    Some(renamed)
}

const STATUS: [&str; 6] = [
    "status",
    "--porcelain",
    "-b",
    "-u",
    "--null",
    // The last one wins: `normal` uses git's untracked cache, which `-u` does not.
    "--untracked-files=normal",
];
const IGNORED: [&str; 6] = [
    "ls-files",
    "--others",
    "--ignored",
    "--exclude-standard",
    "--directory",
    "-z",
];
const UNSTAGED: [&str; 3] = ["diff", "--numstat", "-z"];

/// `parseIgnoredPaths`.
fn ignored_paths(raw: &str) -> Vec<String> {
    raw.split('\0')
        .map(|path| path.strip_suffix('/').unwrap_or(path).to_owned())
        .filter(|path| !path.is_empty())
        .collect()
}

/// The staged and the unstaged files of a git status, and which of them are untracked.
async fn files(
    env: &Env,
    root: &str,
    status: Vec<StatusFile>,
    staged_stats: &HashMap<String, Numstat>,
    unstaged_stats: &HashMap<String, Numstat>,
) -> Result<(Vec<ChangedFile>, Vec<ChangedFile>, Vec<String>), String> {
    let is_untracked = |index: &str, working: &str| index == "?" && working == "?";
    let entries: Vec<&str> = status
        .iter()
        .filter(|file| is_untracked(&file.index, &file.working))
        .map(|file| file.path.as_str())
        .collect();
    let mut expanded = expand(env, root, &entries).await;

    let (mut staged, mut unstaged, mut untracked) = (Vec::new(), Vec::new(), Vec::new());
    for file in status {
        let from = file
            .from
            .filter(|from| !from.is_empty() && *from != file.path);
        if is_untracked(&file.index, &file.working) {
            let files = expanded.remove(&file.path);
            for path in files.unwrap_or_else(|| vec![file.path]) {
                unstaged.push(ChangedFile::untracked(path.clone()));
                untracked.push(path);
            }
            continue;
        }
        if !matches!(file.index.as_str(), " " | "?") {
            let path = file.path.clone();
            staged.push(tracked(staged_stats, path, from.clone(), &file.index));
        }
        if file.working != " " {
            let from = from.filter(|_| file.working == "R");
            unstaged.push(tracked(unstaged_stats, file.path, from, &file.working));
        }
    }
    if !untracked.is_empty() && untracked.len() <= MAX_UNTRACKED_STAT_FILES {
        let folder = root.to_owned();
        let counting = tokio::task::spawn_blocking(move || {
            let root = Path::new(&folder);
            if let Ok(real_root) = std::fs::canonicalize(root) {
                for file in unstaged.iter_mut().filter(|f| f.status == "untracked") {
                    if let Some((lines, binary)) = count_lines(root, &real_root, &file.path) {
                        file.additions = Some(lines);
                        file.deletions = Some(0);
                        file.binary = binary.then_some(true);
                    }
                }
            }
            unstaged
        });
        unstaged = counting.await.map_err(|error| error.to_string())?;
    }
    Ok((staged, unstaged, untracked))
}

/// `getGitStatusSnapshot`. `Err` is git status itself failing, which the original reports.
async fn snapshot(
    env: &Env,
    root: &str,
    explicit: Option<String>,
) -> Result<(Snapshot, Option<(String, String)>), String> {
    let head = run(env, root, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
    let head = js::trim(&head.unwrap_or_default()).to_owned();
    let Base {
        branch: base_branch,
        base_ref,
        fetch,
    } = base_comparison(root, explicit).await.unwrap_or_default();
    let default_name = base_branch.as_deref().unwrap_or(&head);
    let (current, default, status, ignored) = tokio::join!(
        branch(env, root, &head, true, Some(&base_ref)),
        branch(env, root, default_name, base_branch.is_none(), None),
        run(env, root, &STATUS),
        run(env, root, &IGNORED),
    );
    let status = parse_status(&status?).files;
    let against_base = changed_files(env, root, &format!("{base_ref}...HEAD")).await;
    let staged_args = ["diff", "--numstat", "-z", "-M", "--cached"];
    let staged_stats = parse_numstat(&run(env, root, &staged_args).await.unwrap_or_default());
    let unstaged_stats = parse_numstat(&run(env, root, &UNSTAGED).await.unwrap_or_default());
    let (staged, mut unstaged, untracked) =
        files(env, root, status, &staged_stats, &unstaged_stats).await?;
    if untracked.len() <= MAX_UNTRACKED_STAT_FILES {
        let deleted = unstaged.iter().any(|file| file.status == "deleted");
        if deleted && !untracked.is_empty() {
            let renamed = renames(env, root, &untracked).await.unwrap_or_default();
            let new: HashSet<&str> = renamed.iter().map(|f| f.path.as_str()).collect();
            let old: HashSet<&str> = renamed.iter().filter_map(ChangedFile::old_path).collect();
            unstaged.retain(|file| match file.status {
                "deleted" => !old.contains(file.path.as_str()),
                "untracked" => !new.contains(file.path.as_str()),
                _ => true,
            });
            unstaged.extend(renamed);
        }
    }
    let snapshot = Snapshot {
        current,
        default,
        against_base,
        staged,
        unstaged,
        ignored: ignored_paths(&ignored.unwrap_or_default()),
    };
    Ok((snapshot, fetch))
}

/// Whether `path` is one of `scopes` or inside one.
fn covered(scopes: &BTreeSet<String>, path: &str) -> bool {
    let mut folders = path.match_indices('/').map(|(at, _)| &path[..at]);
    scopes.contains(path) || folders.any(|folder| scopes.contains(folder))
}

/// The pathspecs for the changed files. Git shows a repository inside this one as its folder, so
/// a file in there is asked for as that folder.
fn scope(root: &Path, changed: &BTreeSet<String>) -> BTreeSet<String> {
    let mut repositories: HashMap<&str, bool> = HashMap::new();
    let mut scope = BTreeSet::new();
    for path in changed {
        let repository = path
            .match_indices('/')
            .map(|(at, _)| &path[..at])
            .find(|at| {
                *repositories
                    .entry(at)
                    .or_insert_with(|| root.join(at).join(".git").exists())
            });
        let path = repository.unwrap_or(path);
        // A folder is sorted before what is in it.
        if !covered(&scope, path) {
            scope.insert(path.to_owned());
        }
    }
    scope
}

/// The folders in which no change shows in a status: those git's rules ignore, and untracked
/// repositories, which show as their folder alone. `ls-files` also lists as ignored a folder that
/// only happens to hold ignored files, where the next file may show.
pub(crate) async fn quiet_folders(root: &Path) -> HashSet<String> {
    /// More would not fit on a command line; the rest is watched for nothing.
    const MOST: usize = 2_000;
    let root = root.to_string_lossy();
    let env = crate::git_env::for_repo(&root).await;
    let untracked = ["ls-files", "--others", "--exclude-standard", "-z"];
    let (listed, untracked) =
        tokio::join!(run(&env, &root, &IGNORED), run(&env, &root, &untracked));
    let untracked = untracked.unwrap_or_default();
    let repositories = untracked
        .split('\0')
        .filter_map(|path| path.strip_suffix('/'));
    let mut quiet: HashSet<String> = repositories.map(str::to_owned).collect();
    let listed = listed.unwrap_or_default();
    let folders = listed.split('\0').filter_map(|path| path.strip_suffix('/'));
    let mut args = vec!["-c", "core.quotePath=false", "check-ignore", "--"];
    args.extend(folders.take(MOST));
    if args.len() > 4 {
        let ignored = run(&env, &root, &args).await.unwrap_or_default();
        quiet.extend(ignored.lines().map(str::to_owned));
    }
    quiet
}

/// `getGitStatusPartial` and `applyStatusPartial`: the answer with the changed files read again.
/// `None` when only a full walk tells: git failed, or a file may be half of a rename.
async fn patch(
    env: &Env,
    root: &str,
    old: &Snapshot,
    changed: BTreeSet<String>,
) -> Option<Snapshot> {
    let folder = root.to_owned();
    let scope = tokio::task::spawn_blocking(move || scope(Path::new(&folder), &changed)).await;
    let scope = scope.ok()?;
    // Git names an ignored folder once, so the ignored are read by top folder.
    let tops: BTreeSet<String> = scope
        .iter()
        .map(|path| path.split('/').next().unwrap_or(path).to_owned())
        .collect();
    let with = |args: &[&str], paths: &BTreeSet<String>| {
        let specs = paths.iter().map(|path| format!(":(literal){path}"));
        let args = args.iter().map(|arg| (*arg).to_owned());
        let all: Vec<String> = args.chain(["--".to_owned()]).chain(specs).collect();
        async move {
            let all: Vec<&str> = all.iter().map(String::as_str).collect();
            run(env, root, &all).await
        }
    };
    let (status, numbers, ignored) = tokio::join!(
        with(&STATUS, &scope),
        with(&UNSTAGED, &scope),
        with(&IGNORED, &tops),
    );
    let (status, stats) = (
        parse_status(&status.ok()?).files,
        parse_numstat(&numbers.ok()?),
    );
    let ignored = ignored_paths(&ignored.ok()?);
    let (_, new, _) = files(env, root, status, &HashMap::new(), &stats)
        .await
        .ok()?;

    let is = |file: &ChangedFile, wanted: &[&str]| wanted.contains(&file.status);
    let half_of_rename = new.iter().any(|file| is(file, &["deleted"]))
        || old.unstaged.iter().any(|file| {
            let from = file.old_path();
            from.is_some_and(|from| covered(&scope, from) || covered(&scope, &file.path))
        })
        || (new.iter().any(|file| is(file, &["untracked", "added"]))
            && old
                .unstaged
                .iter()
                .any(|file| is(file, &["deleted"]) || file.old_path().is_some()));
    if half_of_rename {
        return None;
    }
    let kept = old.unstaged.iter().filter(|f| !covered(&scope, &f.path));
    let mut unstaged: Vec<ChangedFile> = kept.cloned().chain(new).collect();
    // As a full walk lists them.
    unstaged.sort_by(|a, b| {
        let key = |file: &ChangedFile| (is(file, &["renamed"]), is(file, &["untracked"]));
        (key(a), &a.path).cmp(&(key(b), &b.path))
    });
    let kept = old.ignored.iter().filter(|path| !covered(&tops, path));
    let ignored: BTreeSet<String> = kept.cloned().chain(ignored).collect();
    Some(Snapshot {
        unstaged,
        ignored: ignored.into_iter().collect(),
        ..old.clone()
    })
}

/// One walk of a workspace against one base, and what it found.
#[derive(Default)]
struct Walk {
    last: tokio::sync::Mutex<Option<(Instant, Found)>>,
    /// Someone looks at this workspace: the walk stops waiting among the background ones.
    wanted: Notify,
}
/// `Err` is for the original.
type Found = Result<Arc<Snapshot>, ()>;
/// The workspace, its worktree and the base it is compared with.
type Key = (String, String, Option<String>);

/// `GitStatusRefreshLimiter`: who asks while a walk runs waits for the next one, and all of them
/// share it. At most four walks run, and the background ones leave a place free.
struct Walks {
    running: Mutex<HashMap<Key, Weak<Walk>>>,
    all: Semaphore,
    background: Semaphore,
    limit: Duration,
}

static WALKS: LazyLock<Walks> = LazyLock::new(|| {
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    Walks::new(processors.saturating_sub(1).clamp(1, 4), WALK_LIMIT)
});

impl Walks {
    fn new(places: usize, limit: Duration) -> Self {
        Self {
            running: Mutex::default(),
            all: Semaphore::new(places),
            background: Semaphore::new((places - 1).max(1)),
            limit,
        }
    }

    async fn read<W: Future<Output = Found>>(
        &self,
        key: Key,
        background: bool,
        walk: impl FnOnce() -> W,
    ) -> Found {
        let asked = Instant::now();
        let shared = {
            let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            running.retain(|_, walk| walk.strong_count() > 0);
            let known = running.get(&key).and_then(Weak::upgrade);
            known.unwrap_or_else(|| {
                let walk = Arc::new(Walk::default());
                running.insert(key, Arc::downgrade(&walk));
                walk
            })
        };
        if !background {
            shared.wanted.notify_one();
        }
        let mut last = shared.last.lock().await;
        if let Some((started, found)) = last.as_ref()
            && *started >= asked
        {
            return found.clone();
        }
        let _background = match background {
            true => tokio::select! {
                place = self.background.acquire() => Some(place.map_err(|_| ())?),
                () = shared.wanted.notified() => None,
            },
            false => None,
        };
        let _place = self.all.acquire().await.map_err(|_| ())?;
        let started = Instant::now();
        let found = tokio::time::timeout(self.limit, walk())
            .await
            .unwrap_or(Err(()));
        *last = Some((started, found.clone()));
        found
    }
}

/// A base branch's remote ref in one repository, for all its worktrees (base-ref-freshness.ts).
#[derive(Default)]
struct BaseRef {
    fetched: Option<Instant>,
    fetching: bool,
    moved: Option<Instant>,
    /// The workspaces compared with it.
    readers: HashSet<String>,
}

enum Freshness {
    Fetch,
    /// It moved while this reader's walk ran.
    Stale,
    Fresh,
}

impl BaseRef {
    fn read(&mut self, reader: &str, walk_started: Instant, now: Instant) -> Freshness {
        self.readers.insert(reader.to_owned());
        if self.fetching {
            return Freshness::Fresh;
        }
        if self
            .fetched
            .is_none_or(|at| now.duration_since(at) >= FETCH_EVERY)
        {
            (self.fetched, self.fetching) = (Some(now), true);
            return Freshness::Fetch;
        }
        match self.moved.is_some_and(|at| at >= walk_started) {
            true => Freshness::Stale,
            false => Freshness::Fresh,
        }
    }

    /// The workspaces to tell.
    fn fetched(&mut self, moved: bool) -> Vec<String> {
        self.fetching = false;
        if !moved {
            return Vec::new();
        }
        self.moved = Some(Instant::now());
        self.readers.iter().cloned().collect()
    }
}

type BaseRefs = Mutex<HashMap<(std::path::PathBuf, String), BaseRef>>;

/// `scheduleBaseRefFetch`, and what `runStatusSnapshot` does with its answer.
async fn refresh_base(
    (env, root): (Env, String),
    (remote, branch): (String, String),
    (reader, walk_started): (String, Instant),
    bridge: Bridge,
) {
    static BASE_REFS: LazyLock<BaseRefs> = LazyLock::new(Mutex::default);
    let Ok(common) = run(&env, &root, &["rev-parse", "--git-common-dir"]).await else {
        return;
    };
    let key = (
        Path::new(&root).join(js::trim(&common)),
        format!("{remote}/{branch}"),
    );
    let with = |change: &mut dyn FnMut(&mut BaseRef) -> Vec<String>| {
        let mut refs = BASE_REFS.lock().unwrap_or_else(PoisonError::into_inner);
        change(refs.entry(key.clone()).or_default())
    };
    let mut fetch = false;
    let mut stale = with(
        &mut |base| match base.read(&reader, walk_started, Instant::now()) {
            Freshness::Fetch => {
                fetch = true;
                Vec::new()
            }
            Freshness::Stale => vec![reader.clone()],
            Freshness::Fresh => Vec::new(),
        },
    );
    if fetch {
        let name = format!("refs/remotes/{remote}/{branch}");
        let verify = ["rev-parse", "--verify", "--quiet", &name];
        let before = run(&env, &root, &verify).await.unwrap_or_default();
        let args = ["fetch", &remote, &branch, "--quiet", "--no-tags"];
        let done = tokio::time::timeout(FETCH_LIMIT, run(&env, &root, &args)).await;
        let moved = match done {
            Ok(Ok(_)) => run(&env, &root, &verify).await.unwrap_or_default() != before,
            _ => {
                eprintln!("[git] background fetch of {name} failed in {root}");
                false
            }
        };
        stale = with(&mut |base| base.fetched(moved));
    }
    let messages: Vec<Message> = stale
        .into_iter()
        .map(|workspace_id| {
            record(&workspace_id, None);
            Message::GitChanged {
                workspace_id,
                paths: None,
            }
        })
        .collect();
    if let Err(error) = bridge.publish(&messages).await {
        eprintln!("[git] could not tell that a base branch moved: {error}");
    }
}

/// `runStatusSnapshot`. `None` for the original.
async fn status(
    ctx: &Ctx,
    id: String,
    root: String,
    base: Option<String>,
    background: bool,
) -> Option<Arc<Snapshot>> {
    let bridge = ctx.bridge.clone()?;
    let base = base.filter(|base| !base.is_empty());
    let key = (id.clone(), root.clone(), base.clone());
    if let Some(found) = CACHE.fresh(&key) {
        return Some(found);
    }
    let of = key.clone();
    let walk = || async move {
        let (read, last) = match CACHE.plan(&of) {
            Plan::Fresh(found) => return Ok(found),
            Plan::Patch(read, last, changed) => (read, Some((last, changed))),
            Plan::Full(read) => (read, None),
        };
        let env = crate::git_env::for_repo(&root).await;
        let keep = |found: Snapshot| {
            let found = Arc::new(found);
            CACHE.store(&of, read, &found);
            Ok(found)
        };
        if let Some((last, changed)) = last
            && let Some(found) = patch(&env, &root, &last, changed).await
        {
            return keep(found);
        }
        let started = Instant::now();
        let (snapshot, fetch) = snapshot(&env, &root, base).await.map_err(|_| ())?;
        if let Some(target) = fetch {
            tokio::spawn(refresh_base((env, root), target, (id, started), bridge));
        }
        keep(snapshot)
    };
    WALKS.read(key, background, walk).await.ok()
}

/// `git.getStatus`'s input, as `zod_refusal` checks it.
const STATUS_INPUT: [(&str, Field); 3] = [
    ("workspaceId", Field::String),
    ("baseBranch", Field::OptionalString),
    (
        "priority",
        Field::OptionalEnum(&["foreground", "background"]),
    ),
];

pub async fn get_status(ctx: Ctx, call: Call) -> Answer {
    // With `ORGANON_NEXT_HOST_REST=1` (6-5b) the refusals are answered here, as Node words them.
    let refused = |call: &Call| {
        ctx.next_host_rest
            .then(|| zod_refusal(call, &STATUS_INPUT))
            .flatten()
            .unwrap_or(Answer::Original)
    };
    let (Some(id), Ok(base), Ok(priority)) = (
        input_string(&call, "workspaceId"),
        optional_string(&call, "baseBranch"),
        optional_string(&call, "priority"),
    ) else {
        return refused(&call);
    };
    let background = match priority.as_deref() {
        None | Some("foreground") => false,
        Some("background") => true,
        Some(_) => return refused(&call),
    };
    let root = if ctx.next_host_rest {
        match git_worktree(&ctx, id.clone(), &call.path).await {
            Ok(root) => root,
            Err(refusal) => return refusal.unwrap_or(Answer::Original),
        }
    } else {
        let Some(root) = worktree(&ctx, &call, "workspaceId").await else {
            return Answer::Original;
        };
        root
    };
    let Some(found) = status(&ctx, id, root, base, background).await else {
        return Answer::Original;
    };
    let mut meta = BTreeMap::new();
    let mut files = |name: &str, files: &[ChangedFile]| files_json(name, files, &mut meta);
    let json = json!({
        "currentBranch": found.current.json(),
        "defaultBranch": found.default.json(),
        "againstBase": files("againstBase", &found.against_base),
        "staged": files("staged", &found.staged),
        "unstaged": files("unstaged", &found.unstaged),
        "ignoredPaths": found.ignored,
    });
    Answer::Value(Output::Value { json, meta })
}

/// `sumSnapshotDiffStats`: a path's working tree numbers win over its staged ones, and those over
/// the ones against the base.
fn totals(found: &Snapshot) -> (i64, i64, usize) {
    let files = found.against_base.iter().chain(&found.staged);
    let by_path: HashMap<&str, &ChangedFile> = files
        .chain(&found.unstaged)
        .map(|file| (file.path.as_str(), file))
        .collect();
    let sum = |number: fn(&ChangedFile) -> Option<i64>| {
        by_path.values().filter_map(|file| number(file)).sum()
    };
    (sum(|f| f.additions), sum(|f| f.deletions), by_path.len())
}

pub async fn get_diff_stats_by_workspaces(ctx: Ctx, call: Call) -> Answer {
    let input = super::input::object(&call);
    let ids = input.and_then(|input| {
        let ids = input.get("workspaceIds")?.as_array()?;
        let ids: Option<Vec<String>> = ids.iter().map(|id| Some(id.as_str()?.to_owned())).collect();
        ids.filter(|ids| ids.len() <= MAX_DIFF_STATS_BATCH)
    });
    let (Some(ids), true) = (ids, ctx.bridge.is_some()) else {
        return Answer::Original;
    };
    // A workspace that cannot be read is left out, as the original does.
    let one = |id: String| {
        let ctx = &ctx;
        async move {
            let root = super::git::worktree_of(ctx, id.clone()).await?;
            let found = status(ctx, id.clone(), root, None, true).await?;
            let (additions, deletions, file_count) = totals(&found);
            let mut row = Map::new();
            row.insert("workspaceId".into(), json!(id));
            row.insert("additions".into(), json!(additions));
            row.insert("deletions".into(), json!(deletions));
            row.insert("fileCount".into(), json!(file_count));
            Some(Value::Object(row))
        }
    };
    let workspaces: Vec<Value> = futures_util::stream::iter(ids)
        .map(one)
        .buffer_unordered(DIFF_STATS_CONCURRENCY)
        .filter_map(std::future::ready)
        .collect()
        .await;
    Answer::Value(Output::json(json!({ "workspaces": workspaces })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn found() -> Found {
        Ok(Arc::default())
    }

    #[tokio::test]
    async fn who_asks_during_a_walk_shares_the_next_one() {
        let (walks, count) = (Walks::new(4, WALK_LIMIT), AtomicUsize::new(0));
        let read = |after: u64, base: Option<&str>| {
            let key = ("w".to_owned(), String::new(), base.map(str::to_owned));
            let (walks, count) = (&walks, &count);
            async move {
                tokio::time::sleep(Duration::from_millis(after)).await;
                let walk = || async {
                    count.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    found()
                };
                assert!(walks.read(key, false, walk).await.is_ok());
            }
        };
        tokio::join!(
            read(0, None),
            read(10, None),
            read(20, None),
            read(30, None)
        );
        assert_eq!(count.load(Ordering::Relaxed), 2);
        tokio::join!(read(0, None), read(10, Some("dev")));
        assert_eq!(count.load(Ordering::Relaxed), 4);
    }

    #[tokio::test]
    async fn a_walk_that_hangs_gives_its_place_back() {
        let walks = Walks::new(1, Duration::from_millis(20));
        let key = || ("w".to_owned(), String::new(), None);
        let hung = walks.read(key(), true, std::future::pending).await;
        assert!(hung.is_err());
        let next = walks.read(key(), true, || async { found() }).await;
        assert!(next.is_ok());
    }

    #[tokio::test]
    async fn the_workspace_in_view_does_not_wait_for_the_background_ones() {
        let walks = Walks::new(2, WALK_LIMIT);
        let order = Mutex::new(Vec::new());
        let read = |id: &'static str, after: u64, background: bool| {
            let (walks, order) = (&walks, &order);
            async move {
                tokio::time::sleep(Duration::from_millis(after)).await;
                let walk = || async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    found()
                };
                assert!(
                    walks
                        .read((id.into(), String::new(), None), background, walk)
                        .await
                        .is_ok()
                );
                order
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(id);
            }
        };
        tokio::join!(
            read("a", 0, true),
            read("b", 5, true),
            read("c", 10, true),
            // `viewed` already waits behind them when the user opens it.
            read("viewed", 15, true),
            read("viewed", 20, false),
        );
        let order = order.into_inner().unwrap_or_default();
        let at = |id| order.iter().position(|found| *found == id);
        assert!(at("viewed") < at("c"), "{order:?}");
    }

    #[test]
    fn a_base_is_fetched_every_five_minutes_and_its_readers_are_told() {
        let (mut base, start) = (BaseRef::default(), Instant::now());
        assert!(matches!(base.read("a", start, start), Freshness::Fetch));
        // The running fetch reports this one as well.
        assert!(matches!(base.read("b", start, start), Freshness::Fresh));
        let mut told = base.fetched(true);
        told.sort();
        assert_eq!(told, ["a", "b"]);
        // Its walk began before the branch moved.
        assert!(matches!(base.read("c", start, start), Freshness::Stale));
        let later = Instant::now();
        assert!(matches!(base.read("c", later, later), Freshness::Fresh));
        let due = start + FETCH_EVERY;
        assert!(matches!(base.read("c", due, due), Freshness::Fetch));
        assert!(base.fetched(false).is_empty());
    }

    #[test]
    fn untracked_files_are_counted_as_git_counts_them() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let root = std::fs::canonicalize(folder.path())?;
        let write = |name: &str, bytes: &[u8]| std::fs::write(root.join(name), bytes);
        write("empty", b"")?;
        write("lines", b"a\r\nb\n")?;
        write("open", b"a\nb")?;
        write("nul", b"a\0b\n")?;
        write("Photo.PNG", b"text\n")?;
        write(".png", b"text\n")?;
        write("large", &vec![b'\n'; 1024 * 1024 + 1])?;
        std::os::unix::fs::symlink("/etc/hosts", root.join("outside"))?;
        let count = |name: &str| count_lines(&root, &root, name);
        assert_eq!(count("empty"), Some((0, false)));
        assert_eq!(count("lines"), Some((2, false)));
        assert_eq!(count("open"), Some((2, false)));
        assert_eq!(count("nul"), Some((0, true)));
        assert_eq!(count("Photo.PNG"), Some((0, true)));
        assert_eq!(count(".png"), Some((1, false)));
        assert_eq!(count("large"), None);
        assert_eq!(count("outside"), None);
        assert_eq!(count("gone"), None);
        Ok(())
    }

    #[tokio::test]
    async fn a_moved_base_is_told_to_the_workspaces_that_read_it() -> anyhow::Result<()> {
        let folder = tempfile::tempdir()?;
        let at = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        let (origin, clone) = (at("origin"), at("clone"));
        let env = crate::git_env::for_repo(&origin).await;
        let here = folder.path().to_string_lossy().into_owned();
        let git = |cwd: &str, args: &'static [&'static str]| {
            let (env, cwd) = (env.clone(), cwd.to_owned());
            async move {
                let identity = ["-c", "user.name=F", "-c", "user.email=f@example.com"];
                let args = [&identity[..], &["-c", "commit.gpgsign=false"], args].concat();
                run(&env, &cwd, &args).await.map_err(anyhow::Error::msg)
            }
        };
        git(&here, &["init", "-q", "-b", "main", "origin"]).await?;
        git(&origin, &["commit", "-q", "--allow-empty", "-m", "one"]).await?;
        git(&here, &["clone", "-q", "origin", "clone"]).await?;
        git(&origin, &["commit", "-q", "--allow-empty", "-m", "two"]).await?;
        let (base, seen) = crate::bridge::testing::server(axum::http::StatusCode::OK).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let target = || ("origin".to_owned(), "main".to_owned());
        let read = |id: &str| (id.to_owned(), Instant::now());
        let repo = || (env.clone(), clone.clone());
        refresh_base(repo(), target(), read("w1"), bridge.clone()).await;
        // Fetched a moment ago: not again.
        refresh_base(repo(), target(), read("w2"), bridge).await;
        let (snapshot, _) = snapshot(&env, &clone, None)
            .await
            .map_err(anyhow::Error::msg)?;
        assert_eq!((snapshot.current.behind, snapshot.current.ahead), (1, 0));
        let seen = seen.lock().map(|seen| seen.clone()).unwrap_or_default();
        let messages = json!({ "messages": [{ "kind": "gitChanged", "workspaceId": "w1" }] });
        assert_eq!(
            seen.iter().map(|(_, body)| body).collect::<Vec<_>>(),
            [&messages]
        );
        Ok(())
    }
}
