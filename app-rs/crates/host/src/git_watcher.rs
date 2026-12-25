//! Watches the worktree and git folder of each workspace a client looks at
//! (events/git-watcher.ts, phase 13 wave 6). A change is recorded with the status answers kept here
//! (`git_status`) as it is seen, then sent over the bridge, where the original tells its clients `git:changed` and
//! reads the workspace's branch again.
//!
//! Clients ask with `git:watch` on `/events`. The front door takes those messages here and passes
//! the rest on, so the original's own watcher has nothing to watch.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use rusqlite::OptionalExtension;
use tokio::sync::{Notify, Semaphore};
use tokio::time::{Instant, sleep_until};

use crate::bridge::Message;
use crate::procedures::{Ctx, git_status, read_db};

/// `DEBOUNCE_MS`: after the last of a run of changed files.
const FILES_WAIT: Duration = Duration::from_millis(300);
/// `GIT_DIR_DEBOUNCE_MS`: for changes in the git folder alone, and the longest any change waits.
const LONGEST_WAIT: Duration = Duration::from_secs(1);
/// `RESCAN_INTERVAL_MS`: a workspace that cannot be watched is tried again, and one that is gone
/// or archived is let go.
const SWEEP: Duration = Duration::from_secs(30);
/// `IGNORED_DIRS_REFRESH_MIN_MS`.
const QUIET_EVERY: Duration = Duration::from_secs(5);
/// `MAX_WORKTREE_PATHS_PER_BATCH`: with more, the files are not named.
const MAX_PATHS: usize = 128;
/// `MAX_GIT_WATCHES_PER_CLIENT`.
const MAX_WATCHES: usize = 2000;
const GIT_LIMIT: Duration = Duration::from_secs(3);

pub struct GitWatcher {
    ctx: Ctx,
    /// How many clients look at each workspace, and the task that watches it.
    watched: Mutex<HashMap<String, (usize, tokio::task::AbortHandle)>>,
}

impl GitWatcher {
    pub fn new(ctx: Ctx) -> Arc<Self> {
        Arc::new(Self {
            ctx,
            watched: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, (usize, tokio::task::AbortHandle)>> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn watch(&self, id: &str) {
        let start = || {
            let task = tokio::spawn(keep_watching(self.ctx.clone(), id.to_owned()));
            (0, task.abort_handle())
        };
        self.lock().entry(id.to_owned()).or_insert_with(start).0 += 1;
    }

    fn unwatch(&self, id: &str) {
        let mut watched = self.lock();
        if let Some((clients, task)) = watched.get_mut(id) {
            *clients -= 1;
            if *clients == 0 {
                task.abort();
                watched.remove(id);
            }
        }
    }
}

/// What one `/events` connection watches, until it closes.
pub struct Client {
    watcher: Arc<GitWatcher>,
    ids: HashSet<String>,
}

impl Client {
    pub fn new(watcher: Arc<GitWatcher>) -> Self {
        let ids = HashSet::new();
        Self { watcher, ids }
    }

    /// False for a message that is the original's: anything but a watch this host holds or can
    /// take. One over the limit goes there too, and is refused or watched there.
    pub fn takes(&mut self, message: &str) -> bool {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Command {
            r#type: String,
            workspace_id: String,
        }
        let Ok(Command {
            r#type,
            workspace_id,
        }) = serde_json::from_str(message)
        else {
            return false;
        };
        let known = self.ids.contains(&workspace_id);
        match r#type.as_str() {
            "git:watch" if !known && self.ids.len() < MAX_WATCHES => {
                self.watcher.watch(&workspace_id);
                self.ids.insert(workspace_id)
            }
            "git:watch" => known,
            "git:unwatch" if known => {
                self.watcher.unwatch(&workspace_id);
                self.ids.remove(&workspace_id)
            }
            _ => false,
        }
    }

    /// The original's answer to a `git:watch` it would refuse at the limit, for a host with no
    /// original to send it to: the client drops its watch and asks again later.
    pub fn refusal(&self, message: &str) -> Option<String> {
        let command: serde_json::Value = serde_json::from_str(message).ok()?;
        let workspace_id = command["workspaceId"].as_str()?;
        let refused = command["type"] == "git:watch"
            && !self.ids.contains(workspace_id)
            && self.ids.len() >= MAX_WATCHES;
        refused.then(|| {
            serde_json::json!({
                "type": "error",
                "code": "git-watch-cap",
                "workspaceId": workspace_id,
                "message": "Too many git watches for this client",
            })
            .to_string()
        })
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.ids.iter().for_each(|id| self.watcher.unwatch(id));
    }
}

async fn keep_watching(ctx: Ctx, id: String) {
    loop {
        if let Ok(Some(root)) = worktree(&ctx, &id).await {
            watch(&ctx, &id, &root).await;
        }
        tokio::time::sleep(SWEEP).await;
    }
}

/// The worktree of a workspace that is not archived and has its folder. `Err` when the database
/// could not be read.
async fn worktree(ctx: &Ctx, id: &str) -> Result<Option<String>, ()> {
    let id = id.to_owned();
    let sql = "select worktree_path from workspaces where id = ?1 and archived_at is null";
    let path: Option<String> = read_db(ctx, move |conn| {
        conn.query_row(sql, [id], |r| r.get(0)).optional()
    })
    .await
    .ok_or(())?;
    Ok(path.filter(|path| Path::new(path).is_dir()))
}

/// Stopping a watcher waits for its thread, so not on one that serves calls.
struct Stopping(Option<notify::RecommendedWatcher>);

impl Drop for Stopping {
    fn drop(&mut self) {
        let watcher = self.0.take();
        tokio::task::spawn_blocking(move || drop(watcher));
    }
}

/// Until the workspace or its folder is gone. `None` when it cannot be watched.
async fn watch(ctx: &Ctx, id: &str, root: &str) -> Option<()> {
    /// A window asks for all its workspaces at once.
    static STARTING: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(4));
    let place = STARTING.acquire().await.ok()?;
    // FSEvents reports real paths.
    let real = tokio::fs::canonicalize(root).await.ok()?;
    let git_dir = crate::git::absolute_git_dir(&real);
    let git_dir = tokio::time::timeout(GIT_LIMIT, git_dir).await.ok()?.ok()?;
    let changes = Arc::new(Changes::new(id.to_owned(), real, git_dir));
    let seen = changes.clone();
    let start = tokio::task::spawn_blocking(move || {
        let on_event = seen.clone();
        let mut watcher = notify::recommended_watcher(move |event| on_event.add(event))?;
        watcher.watch(&seen.root, RecursiveMode::Recursive)?;
        if !seen.git_dir.starts_with(&seen.root) {
            watcher.watch(&seen.git_dir, RecursiveMode::Recursive)?;
        }
        notify::Result::Ok(watcher)
    });
    let _watcher = match start.await.ok()? {
        Ok(watcher) => Stopping(Some(watcher)),
        Err(error) => {
            eprintln!("[git-watcher] could not watch {root}: {error}");
            return None;
        }
    };
    let _answers = git_status::attach(id, root);
    changes.list_quiet().await;
    drop(place);
    let mut listed = Instant::now();
    // What changed before the watch began was not seen.
    changes.all();

    let mut sweep = tokio::time::interval_at(Instant::now() + SWEEP, SWEEP);
    loop {
        let due = changes.due();
        tokio::select! {
            () = changes.changed.notified() => {}
            () = async {
                match due {
                    Some(at) => sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {
                let message = Message::GitChanged {
                    workspace_id: id.to_owned(),
                    paths: changes.take(),
                };
                if let Some(bridge) = &ctx.bridge
                    && let Err(error) = bridge.publish(&[message]).await
                {
                    eprintln!("[git-watcher] could not tell that {id} changed: {error:#}");
                }
                // A change can also change what git ignores: a build folder that appears.
                if changes.lock().rules_changed || listed.elapsed() >= QUIET_EVERY {
                    changes.list_quiet().await;
                    listed = Instant::now();
                }
            }
            _ = sweep.tick() => {
                if worktree(ctx, id).await.is_ok_and(|now| now.as_deref() != Some(root)) {
                    return Some(());
                }
            }
        }
    }
}

struct Changes {
    id: String,
    root: PathBuf,
    git_dir: PathBuf,
    changed: Notify,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// Folders relative to the worktree in which no change shows in a status
    /// (`git_status::quiet_folders`).
    quiet: HashSet<String>,
    /// Since they were listed: what git ignores or tracks.
    rules_changed: bool,
    batch: Option<Batch>,
}

struct Batch {
    /// The changed files; `None` when any file may have.
    files: Option<BTreeSet<String>>,
    in_git_dir: bool,
    due: Instant,
    latest: Instant,
}

impl Changes {
    fn new(id: String, root: PathBuf, git_dir: PathBuf) -> Self {
        Self {
            id,
            root,
            git_dir,
            changed: Notify::new(),
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn due(&self) -> Option<Instant> {
        self.lock().batch.as_ref().map(|batch| batch.due)
    }

    /// The files that changed, or `None` when any may have.
    fn take(&self) -> Option<Vec<String>> {
        let batch = self.lock().batch.take()?;
        let files = batch.files.filter(|_| !batch.in_git_dir)?;
        Some(files.into_iter().collect())
    }

    fn all(&self) {
        self.any(&mut self.lock(), Instant::now());
    }

    /// Any file may have changed.
    fn any(&self, state: &mut State, now: Instant) {
        git_status::record(&self.id, None);
        state.change(now, |batch| batch.files = None);
        self.changed.notify_one();
    }

    fn add(&self, event: notify::Result<notify::Event>) {
        match event {
            // Reads, which Linux reports: a git status is one.
            Ok(event) if event.kind.is_access() => {}
            Ok(event) if !event.need_rescan() => {
                for path in event.paths {
                    self.see(&path, Instant::now());
                }
            }
            _ => self.all(),
        }
    }

    fn see(&self, path: &Path, now: Instant) {
        let mut state = self.lock();
        if let Ok(inside) = path.strip_prefix(&self.git_dir) {
            let first = inside.iter().next().and_then(|name| name.to_str());
            // Their change never changes a status. `worktrees` is the other worktrees' own state,
            // and git status itself writes to `fsmonitor--daemon`.
            let quiet = [
                "objects",
                "lfs",
                "logs",
                "worktrees",
                "fsmonitor--daemon",
                "FETCH_HEAD",
            ];
            if first.is_some_and(|first| quiet.contains(&first)) {
                return;
            }
            // A file tracked now shows, also in a folder the rules ignore.
            state.rules_changed |=
                [Path::new("index"), Path::new("info/exclude")].contains(&inside);
            git_status::record(&self.id, None);
            state.change(now, |batch| batch.in_git_dir = true);
            self.changed.notify_one();
            return;
        }
        let Ok(inside) = path.strip_prefix(&self.root) else {
            return;
        };
        // shortcut: a name outside ASCII may be spelled another way than git spells it, so it
        // counts as any file. Normalize both to NFC if such files make the walks frequent.
        let name = inside.to_str().filter(|n| !n.is_empty() && n.is_ascii());
        let Some(name) = name else {
            return self.any(&mut state, now);
        };
        // A folder that becomes a repository, or no longer is one.
        let repository = name.ends_with("/.git");
        if state.hides(name) && !repository {
            return;
        }
        if repository || name == ".gitignore" || name.ends_with("/.gitignore") {
            // Any file may show now, or no longer.
            state.quiet.clear();
            state.rules_changed = true;
            return self.any(&mut state, now);
        }
        git_status::record(&self.id, Some(&[name.to_owned()]));
        state.change(now, |batch| {
            batch.files = batch.files.take().and_then(|mut files| {
                files.insert(name.to_owned());
                (files.len() <= MAX_PATHS).then_some(files)
            });
        });
        self.changed.notify_one();
    }

    async fn list_quiet(&self) {
        self.lock().rules_changed = false;
        let listed = tokio::time::timeout(GIT_LIMIT, git_status::quiet_folders(&self.root)).await;
        let listed = listed.unwrap_or_default();
        let mut state = self.lock();
        // The rules that changed meanwhile are listed after the next batch.
        if !state.rules_changed {
            // What changed in a folder before it left the list was not recorded.
            let left = !state.quiet.is_subset(&listed);
            state.quiet = listed;
            if left {
                self.any(&mut state, Instant::now());
            }
        }
    }
}

impl State {
    fn change(&mut self, now: Instant, change: impl FnOnce(&mut Batch)) {
        let batch = self.batch.get_or_insert_with(|| Batch {
            files: Some(BTreeSet::new()),
            in_git_dir: false,
            due: now + LONGEST_WAIT,
            latest: now + LONGEST_WAIT,
        });
        change(batch);
        if !batch.files.as_ref().is_some_and(BTreeSet::is_empty) {
            batch.due = batch.latest.min(now + FILES_WAIT);
        }
    }

    /// Whether a change of this path is not looked at: it is the link to the git folder, in a quiet
    /// one, or where other tools keep their worktrees.
    fn hides(&self, name: &str) -> bool {
        let of_git = name == ".git" || name.starts_with(".git/");
        let mut folders = name.match_indices('/').map(|(at, _)| &name[..at]);
        of_git
            || folders.any(|folder| {
                self.quiet.contains(folder)
                    || [".worktrees", ".conductor", ".claude/worktrees"]
                        .iter()
                        .any(|known| Path::new(folder).ends_with(known))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes() -> Changes {
        Changes::new("w".into(), "/r".into(), "/r/.git".into())
    }

    fn names(changes: &Changes) -> Option<Vec<String>> {
        assert!(changes.due().is_some(), "nothing changed");
        changes.take()
    }

    #[test]
    fn only_what_can_change_a_status_counts() {
        let (changes, now) = (changes(), Instant::now());
        changes.lock().quiet = ["target".to_owned(), "app/dist".to_owned()].into();
        for quiet in [
            ".git/objects/ab/cdef",
            ".git/FETCH_HEAD",
            ".git/logs/HEAD",
            ".git/worktrees/other/HEAD",
            ".git/fsmonitor--daemon/cookies/1",
            "target/debug/host",
            "app/dist/.gitignore",
            "app/.worktrees/other/a.rs",
            ".claude/worktrees/other/a.rs",
        ] {
            changes.see(&Path::new("/r").join(quiet), now);
            assert!(changes.due().is_none(), "{quiet}");
        }
        changes.see(Path::new("/elsewhere/a.rs"), now);
        assert!(changes.due().is_none());

        changes.see(Path::new("/r/src/a.rs"), now);
        changes.see(Path::new("/r/targets/b.rs"), now);
        let files = ["src/a.rs".to_owned(), "targets/b.rs".to_owned()];
        assert_eq!(names(&changes), Some(files.to_vec()));
        for any in [
            "/r/.git/index",
            "/r",
            "/r/src/é.rs",
            "/r/sub/.git",
            "/r/src/.gitignore",
        ] {
            changes.see(Path::new("/r/src/a.rs"), now);
            changes.see(Path::new(any), now);
            assert_eq!(names(&changes), None, "{any}");
        }
        // The rules changed, so nothing is known to be ignored.
        changes.see(Path::new("/r/target/debug/host"), now);
        assert_eq!(names(&changes), Some(vec!["target/debug/host".to_owned()]));
        for n in 0..=MAX_PATHS {
            changes.see(&Path::new("/r").join(n.to_string()), now);
        }
        assert_eq!(names(&changes), None);
    }

    #[test]
    fn files_wait_for_the_last_one_and_the_git_folder_for_a_second() {
        let (changes, now) = (changes(), Instant::now());
        let after = |ms| now + Duration::from_millis(ms);
        changes.see(Path::new("/r/.git/HEAD"), now);
        changes.see(Path::new("/r/.git/index"), after(400));
        assert_eq!(changes.due(), Some(after(1000)));
        changes.see(Path::new("/r/a"), after(500));
        assert_eq!(changes.due(), Some(after(800)));
        changes.see(Path::new("/r/a"), after(900));
        assert_eq!(changes.due(), Some(after(1000)), "never longer");
    }

    #[tokio::test]
    async fn a_client_holds_its_watches_until_it_is_gone() {
        let watcher = GitWatcher::new(Ctx::from_env(|_| None));
        let of = |kind: &str, id: &str| format!(r#"{{"type":"{kind}","workspaceId":"{id}"}}"#);
        let clients = |id: &str| watcher.lock().get(id).map(|(clients, _)| *clients);
        let mut one = Client::new(watcher.clone());
        let mut two = Client::new(watcher.clone());
        assert!(one.takes(&of("git:watch", "w")) && one.takes(&of("git:watch", "w")));
        assert!(two.takes(&of("git:watch", "w")));
        assert_eq!(clients("w"), Some(2));
        assert!(!one.takes(&of("fs:watch", "w")) && !one.takes("nonsense"));
        assert!(!one.takes(&of("git:unwatch", "other")));
        assert!(one.takes(&of("git:unwatch", "w")));
        assert_eq!(clients("w"), Some(1));
        drop(one);
        assert_eq!(clients("w"), Some(1));
        drop(two);
        assert_eq!(clients("w"), None);
        let mut many = Client::new(watcher.clone());
        assert!((0..MAX_WATCHES).all(|n| many.takes(&of("git:watch", &n.to_string()))));
        assert!(!many.takes(&of("git:watch", "one more")));
    }
}
