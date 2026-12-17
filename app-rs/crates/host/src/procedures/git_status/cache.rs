//! The last answer of each workspace the git watcher looks at (git-status-store.ts), one per base
//! it is compared with. A change that names its files has only those read again.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use super::{FETCH_EVERY, Key, Snapshot};

/// `MAX_PENDING_PATHS`: with more, reading them costs as much as a full walk.
const MAX_PENDING_PATHS: usize = 1_000;
/// `MAX_VARIANTS_PER_WORKSPACE`; the least recently walked one goes.
const MAX_BASES: usize = 4;

struct Variant {
    base: Option<String>,
    /// The read that may put its answer here.
    read: u64,
    /// Taken by the read that patches it: one that fails leaves nothing.
    snapshot: Option<Arc<Snapshot>>,
    /// When all of it was last read. The watcher does not see a branch that moved in the folder
    /// linked worktrees share, so an answer is not kept for longer than its base branch is.
    walked: Instant,
    /// The files changed since `snapshot`; `None` when any file may have.
    pending: Option<BTreeSet<String>>,
}

struct Watched {
    watch: u64,
    root: String,
    /// The least recently walked one first.
    variants: Vec<Variant>,
}

#[derive(Default)]
pub(super) struct Cache {
    workspaces: Mutex<HashMap<String, Watched>>,
    last_id: AtomicU64,
}

pub(super) static CACHE: LazyLock<Cache> = LazyLock::new(Cache::default);

/// What a read has to do, and the id it stores its answer with.
pub(super) enum Plan {
    Fresh(Arc<Snapshot>),
    Patch(u64, Arc<Snapshot>, BTreeSet<String>),
    Full(u64),
}

impl Cache {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Watched>> {
        self.workspaces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn next_id(&self) -> u64 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The answer, when nothing changed since it was read.
    pub(super) fn fresh(&self, (id, root, base): &Key) -> Option<Arc<Snapshot>> {
        let workspaces = self.lock();
        let watched = workspaces.get(id).filter(|w| w.root == *root)?;
        let variant = watched.variants.iter().find(|v| v.base == *base)?;
        if variant.walked.elapsed() >= FETCH_EVERY {
            return None;
        }
        let unchanged = variant.pending.as_ref().is_some_and(BTreeSet::is_empty);
        variant.snapshot.clone().filter(|_| unchanged)
    }

    pub(super) fn plan(&self, key: &Key) -> Plan {
        if let Some(found) = self.fresh(key) {
            return Plan::Fresh(found);
        }
        let read = self.next_id();
        let (id, root, base) = key;
        let mut workspaces = self.lock();
        let watched = workspaces.get_mut(id).filter(|w| w.root == *root);
        let Some(Watched { variants, .. }) = watched else {
            return Plan::Full(read);
        };
        let known = variants.iter().position(|v| v.base == *base);
        let before = known
            .map(|at| variants.remove(at))
            .filter(|v| v.walked.elapsed() < FETCH_EVERY);
        let last = before.and_then(|v| Some((v.walked, v.snapshot?, v.pending?)));
        if variants.len() >= MAX_BASES {
            variants.remove(0);
        }
        variants.push(Variant {
            base: base.clone(),
            read,
            snapshot: None,
            walked: last.as_ref().map_or_else(Instant::now, |(at, ..)| *at),
            pending: Some(BTreeSet::new()),
        });
        match last {
            Some((_, snapshot, paths)) => Plan::Patch(read, snapshot, paths),
            None => Plan::Full(read),
        }
    }

    /// Keeps an answer, unless the workspace is no longer watched or any file may have changed
    /// since the read began.
    pub(super) fn store(&self, (id, ..): &Key, read: u64, snapshot: &Arc<Snapshot>) {
        if let Some(watched) = self.lock().get_mut(id)
            && let Some(variant) = watched.variants.iter_mut().find(|v| v.read == read)
            && variant.pending.is_some()
        {
            variant.snapshot = Some(snapshot.clone());
        }
    }

    fn record(&self, id: &str, paths: Option<&[String]>) {
        if let Some(watched) = self.lock().get_mut(id) {
            for variant in &mut watched.variants {
                let all = variant.pending.take().zip(paths).map(|(mut all, paths)| {
                    all.extend(paths.iter().cloned());
                    all
                });
                variant.pending = all.filter(|all| all.len() <= MAX_PENDING_PATHS);
            }
        }
    }

    fn attach(&self, id: &str, root: &str) -> u64 {
        let watched = Watched {
            watch: self.next_id(),
            root: root.to_owned(),
            variants: Vec::new(),
        };
        let watch = watched.watch;
        self.lock().insert(id.to_owned(), watched);
        watch
    }

    fn detach(&self, id: &str, watch: u64) {
        let mut workspaces = self.lock();
        if workspaces.get(id).is_some_and(|w| w.watch == watch) {
            workspaces.remove(id);
        }
    }
}

/// `recordChange`: these files changed, or any file may have.
pub(crate) fn record(workspace_id: &str, paths: Option<&[String]>) {
    CACHE.record(workspace_id, paths);
}

/// Answers for the workspace at `root` are kept while this is held: its changes are recorded.
pub(crate) struct Attached(String, u64);

pub(crate) fn attach(workspace_id: &str, root: &str) -> Attached {
    Attached(workspace_id.to_owned(), CACHE.attach(workspace_id, root))
}

impl Drop for Attached {
    fn drop(&mut self) {
        CACHE.detach(&self.0, self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(base: &str) -> Key {
        ("w".into(), "/w".into(), Some(base.into()))
    }

    fn read(cache: &Cache, base: &str) {
        if let Plan::Full(read) | Plan::Patch(read, ..) = cache.plan(&key(base)) {
            cache.store(&key(base), read, &Arc::default());
        }
    }

    #[test]
    fn a_change_is_read_again_and_nothing_else() {
        let cache = Cache::default();
        read(&cache, "a");
        assert!(cache.fresh(&key("a")).is_none(), "nobody watches it");

        cache.attach("w", "/w");
        read(&cache, "a");
        read(&cache, "b");
        assert!(cache.fresh(&key("a")).is_some());
        let moved = ("w".into(), "/elsewhere".into(), Some("a".into()));
        assert!(cache.fresh(&moved).is_none(), "another folder is watched");
        assert!(matches!(cache.plan(&moved), Plan::Full(_)));
        let paths = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        cache.record("w", Some(&paths(&["x", "y"])));
        cache.record("w", Some(&paths(&["x"])));
        let Plan::Patch(patch, _, changed) = cache.plan(&key("a")) else {
            panic!("the named files are enough");
        };
        assert_eq!(changed.into_iter().collect::<Vec<_>>(), ["x", "y"]);
        // Lands while that read runs: the next one reads it.
        cache.record("w", Some(&paths(&["z"])));
        cache.store(&key("a"), patch, &Arc::default());
        let Plan::Patch(failed, _, changed) = cache.plan(&key("a")) else {
            panic!("z is not read yet");
        };
        assert_eq!(changed.into_iter().collect::<Vec<_>>(), ["z"]);
        // That read failed.
        assert!(matches!(cache.plan(&key("a")), Plan::Full(read) if read != failed));
    }

    #[test]
    fn a_change_to_any_file_during_a_read_is_not_kept_as_its_answer() {
        let cache = Cache::default();
        cache.attach("w", "/w");
        let Plan::Full(walk) = cache.plan(&key("a")) else {
            panic!("nothing is known yet");
        };
        cache.record("w", None);
        cache.store(&key("a"), walk, &Arc::default());
        assert!(cache.fresh(&key("a")).is_none());
        let many: Vec<String> = (0..=MAX_PENDING_PATHS).map(|n| n.to_string()).collect();
        read(&cache, "a");
        cache.record("w", Some(&many));
        assert!(matches!(cache.plan(&key("a")), Plan::Full(_)));
    }

    #[test]
    fn a_watch_that_ended_takes_its_own_answers_only() {
        let cache = Cache::default();
        let first = cache.attach("w", "/w");
        let Plan::Full(walk) = cache.plan(&key("a")) else {
            panic!("nothing is known yet");
        };
        let second = cache.attach("w", "/w");
        cache.store(&key("a"), walk, &Arc::default());
        assert!(cache.fresh(&key("a")).is_none(), "read for the first watch");
        read(&cache, "a");
        cache.detach("w", first);
        assert!(cache.fresh(&key("a")).is_some());
        for base in ["b", "c", "d", "e"] {
            read(&cache, base);
        }
        assert!(cache.fresh(&key("a")).is_none(), "the oldest base goes");
        cache.detach("w", second);
        assert!(cache.fresh(&key("e")).is_none());
    }
}
