use super::*;

use serde::Deserialize;

#[derive(Deserialize)]
struct Vectors {
    reconcile: Vec<ReconcileVector>,
}

#[derive(Deserialize)]
struct ReconcileVector {
    events: Vec<FsEvent>,
    reconciled: Vec<FsEvent>,
}

/// `scripts/watch-event-vectors.ts` writes these from workspace-fs's own functions.
fn vectors() -> Vectors {
    serde_json::from_str(include_str!("../../tests/watch_event_vectors.json")).unwrap()
}

#[test]
fn rename_pairing_matches_workspace_fs() {
    for (n, vector) in vectors().reconcile.into_iter().enumerate() {
        assert_eq!(
            reconcile_renames(vector.events),
            vector.reconciled,
            "vector {n}"
        );
    }
}

#[test]
fn pruned_folders_are_those_the_path_is_in() {
    let prefixes = vec!["dist".to_owned(), "a/nested".to_owned()];
    let pruned = |relative: &str| is_rel_path_under_pruned_dirs(relative, &prefixes);
    for path in [
        ".git/HEAD",
        "sub/.git/index",
        ".worktrees/w/a.ts",
        ".conductor/x",
        ".claude/worktrees/w/a.ts",
        "dist/a.js",
        "a/nested/b/c",
    ] {
        assert!(pruned(path), "{path}");
    }
    for path in [
        ".git",
        ".worktrees",
        "a.ts",
        ".claude/settings.json",
        "distant/a",
        "a/nested",
    ] {
        assert!(!pruned(path), "{path}");
    }
    assert!(is_safe_rel_dir("a/b") && !is_safe_rel_dir("") && !is_safe_rel_dir("/a"));
    assert!(!is_safe_rel_dir("a/../b"));
}

fn event(path: &str) -> FsEvent {
    FsEvent {
        kind: Kind::Update,
        absolute_path: path.to_owned(),
        old_absolute_path: None,
        is_directory: Some(false),
    }
}

#[test]
fn the_throttle_sends_a_chunk_at_once_then_one_per_delay() {
    let now = Instant::now();
    let mut throttle = Throttle::default();
    assert!(throttle.work((0..CHUNK + 1).map(|n| event(&n.to_string())).collect()));
    assert_eq!(throttle.take(now).map(|c| c.len()), Some(CHUNK));
    assert_eq!(throttle.next_at, Some(now + CHUNK_EVERY));
    assert!(throttle.take(now + CHUNK_EVERY / 2).is_none());
    assert_eq!(throttle.take(now + CHUNK_EVERY).map(|c| c.len()), Some(1));
    assert!(throttle.take(now + CHUNK_EVERY * 2).is_none());
    assert_eq!(throttle.next_at, None);

    let mut full = Throttle::default();
    assert!(full.work(vec![event("a"); MOST_BUFFERED + CHUNK]));
    assert!(!full.work(vec![event("b")]), "a first chunk goes at once");
    full.take(now);
    assert!(!full.work(vec![event("b")]), "the timer is armed");
}

#[test]
fn known_files_keep_the_newest() {
    let mut known = Known::default();
    for n in 0..=FILES_KEPT {
        known.file(&n.to_string());
    }
    known.file("1");
    known.file("new");
    assert_eq!(known.files.len(), FILES_KEPT);
    assert!(known.files.contains_key("1") && !known.files.contains_key("0"));
    assert!(!known.files.contains_key("2"));
    known.directory("1");
    assert!(known.directories.contains("1") && !known.files.contains_key("1"));
}

/// A scratch folder as it is asked for: on macOS a temporary folder's real path differs.
fn scratch() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let asked = dir.path().to_string_lossy().into_owned();
    (dir, asked)
}

fn git(dir: &str, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(["-C", dir])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[test]
fn nested_repositories_are_found_and_not_entered() {
    let (_dir, root) = scratch();
    for folder in ["a/.git", "a/inner/.git", "node_modules/m/.git", "b/c", "d"] {
        std::fs::create_dir_all(format!("{root}/{folder}")).unwrap();
    }
    std::fs::write(format!("{root}/b/c/.git"), "gitdir: elsewhere").unwrap();
    std::os::unix::fs::symlink(format!("{root}/a"), format!("{root}/d/link")).unwrap();
    let mut found = nested_repositories(Path::new(&root));
    found.sort();
    assert_eq!(found, ["a", "b/c"]);
}

/// Every event until one matches, or a panic with what came.
async fn until(subscription: &mut Subscription, wanted: impl Fn(&FsEvent) -> bool) -> Vec<FsEvent> {
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match tokio::time::timeout_at(deadline, subscription.events.recv()).await {
            Ok(Some(batch)) => {
                let done = batch.iter().any(&wanted);
                seen.extend(batch);
                if done {
                    return seen;
                }
            }
            _ => panic!("not seen; came: {seen:#?}"),
        }
    }
}

/// FSEvents may miss what happens just after a stream starts: write until something comes.
async fn warm_up(subscription: &mut Subscription, root: &str) {
    let file = format!("{root}/warm-up");
    for n in 0..25 {
        std::fs::write(&file, n.to_string()).unwrap();
        let wait = tokio::time::timeout(Duration::from_millis(200), subscription.events.recv());
        if let Ok(Some(batch)) = wait.await
            && batch.iter().any(|e| e.absolute_path == file)
        {
            return;
        }
    }
    panic!("the watch never started");
}

fn is(kind: Kind, path: String, is_directory: bool) -> impl Fn(&FsEvent) -> bool {
    move |e| e.kind == kind && e.absolute_path == path && e.is_directory == Some(is_directory)
}

#[tokio::test]
async fn changes_come_in_the_asked_form() {
    let (_dir, root) = scratch();
    let watches = Watches::new();
    let mut subscription = watches.subscribe(&root).await.unwrap();
    let first = subscription.events.recv().await.unwrap();
    assert_eq!(
        first,
        [FsEvent {
            kind: Kind::Overflow,
            absolute_path: root.clone(),
            old_absolute_path: None,
            is_directory: Some(true),
        }]
    );
    warm_up(&mut subscription, &root).await;

    let file = format!("{root}/a.txt");
    std::fs::write(&file, "one").unwrap();
    until(&mut subscription, is(Kind::Create, file.clone(), false)).await;
    std::fs::write(&file, "two").unwrap();
    until(&mut subscription, is(Kind::Update, file.clone(), false)).await;
    // @parcel/watcher: a delete of the temporary file and a create, which pair up.
    let saved = format!("{root}/.a.txt.tmp");
    std::fs::write(&saved, "three").unwrap();
    std::fs::rename(&saved, &file).unwrap();
    let seen = until(&mut subscription, |e| e.kind == Kind::Rename).await;
    let rename = seen.iter().find(|e| e.kind == Kind::Rename).unwrap();
    assert_eq!(
        (
            rename.old_absolute_path.as_deref(),
            rename.absolute_path.as_str()
        ),
        (Some(saved.as_str()), file.as_str())
    );
    // @parcel/watcher: a change. Not for `a.txt`: FSEvents keeps its renamed flag a while, and
    // both then say create.
    let other = format!("{root}/b.txt");
    std::fs::write(&other, "one").unwrap();
    until(&mut subscription, is(Kind::Create, other.clone(), false)).await;
    std::fs::remove_file(&other).unwrap();
    std::fs::write(&other, "two").unwrap();
    until(&mut subscription, is(Kind::Update, other.clone(), false)).await;
    std::fs::remove_file(&file).unwrap();
    until(&mut subscription, is(Kind::Delete, file.clone(), false)).await;

    let folder = format!("{root}/d");
    std::fs::create_dir(&folder).unwrap();
    until(&mut subscription, is(Kind::Create, folder.clone(), true)).await;
    let moved = format!("{root}/e");
    std::fs::rename(&folder, &moved).unwrap();
    let seen = until(&mut subscription, |e| e.kind == Kind::Rename).await;
    let rename = seen.iter().find(|e| e.kind == Kind::Rename).unwrap();
    assert_eq!(rename.old_absolute_path.as_deref(), Some(folder.as_str()));
    assert_eq!(
        (rename.absolute_path.as_str(), rename.is_directory),
        (moved.as_str(), Some(true))
    );
}

#[tokio::test]
async fn pruned_folders_send_nothing() {
    let (_dir, root) = scratch();
    git(&root, &["init", "-q"]);
    std::fs::write(format!("{root}/.gitignore"), "ignored/\n").unwrap();
    for folder in ["ignored", "nested/.git", ".worktrees/w", "kept"] {
        std::fs::create_dir_all(format!("{root}/{folder}")).unwrap();
    }
    std::fs::write(format!("{root}/ignored/old"), "").unwrap();
    assert_eq!(git_ignored_dirs(&root).await, ["ignored"]);

    let watches = Watches::new();
    let mut subscription = watches.subscribe(&root).await.unwrap();
    warm_up(&mut subscription, &root).await;
    for file in [".git/x", "ignored/y", "nested/z", ".worktrees/w/a"] {
        std::fs::write(format!("{root}/{file}"), "").unwrap();
    }
    std::fs::create_dir(format!("{root}/.conductor")).unwrap();
    std::fs::write(format!("{root}/kept/.git"), "gitdir: elsewhere").unwrap();
    let kept = format!("{root}/kept/a");
    std::fs::write(&kept, "").unwrap();
    let seen = until(&mut subscription, |e| e.absolute_path == kept).await;
    let leaked: Vec<_> = seen
        .iter()
        .filter(|e| {
            ["/.git/", "/ignored/", "/nested/", "/.worktrees/"]
                .iter()
                .any(|folder| e.absolute_path.contains(folder))
                || e.absolute_path.ends_with("/.conductor")
                || e.absolute_path.ends_with("/.git")
        })
        .collect();
    assert!(leaked.is_empty(), "{leaked:#?}");
}

#[tokio::test]
async fn subscribers_share_one_watch() {
    let (_dir, root) = scratch();
    let watches = Watches::new();
    let mut one = watches.subscribe(&root).await.unwrap();
    let mut two = watches.subscribe(&format!("{root}/")).await.unwrap();
    assert_eq!(watches.roots.lock().unwrap().len(), 1);
    assert_eq!(one.events.recv().await.unwrap()[0].kind, Kind::Overflow);
    warm_up(&mut one, &root).await;
    let file = format!("{root}/shared");
    std::fs::write(&file, "").unwrap();
    until(&mut one, |e| e.absolute_path == file).await;
    let seen = until(&mut two, |e| e.absolute_path == file).await;
    assert!(
        seen.iter().all(|e| e.kind != Kind::Overflow),
        "only who saw it start"
    );

    let root_watch = Arc::downgrade(&one.root);
    drop(one);
    assert!(root_watch.upgrade().is_some());
    drop(two);
    assert!(root_watch.upgrade().is_none());
}

#[tokio::test]
async fn a_folder_that_cannot_be_watched_says_why() {
    let (_dir, root) = scratch();
    let watches = Watches::new();
    let missing = format!("{root}/missing");
    let error = watches.subscribe(&missing).await.err().unwrap();
    assert_eq!(
        error,
        format!("Cannot watch path: path does not exist: {missing}")
    );
    let file = format!("{root}/file");
    std::fs::write(&file, "").unwrap();
    let error = watches.subscribe(&file).await.err().unwrap();
    assert_eq!(
        error,
        format!("Cannot watch path: path is not a directory: {file}")
    );
    assert!(watches.roots.lock().unwrap().is_empty());
}

#[test]
fn overflows_are_answered_once_per_window() {
    let t0 = Instant::now();
    let at = |secs: u64| t0 + Duration::from_secs(secs);
    let mut rescan = Rescan::default();
    rescan.overflowed(t0);
    assert!(!rescan.fire(at(4)));
    assert!(rescan.fire(at(5)), "a window after the last one");
    assert_eq!(rescan.at, None);
    rescan.overflowed(at(6));
    rescan.overflowed(at(10));
    assert!(!rescan.fire(at(16)), "it trails the last overflow");
    assert_eq!(rescan.at, Some(at(20)));
    assert!(rescan.fire(at(20)));
    assert_eq!(rescan.window, Duration::from_secs(20));

    let mut steady = Rescan::default();
    for second in 0..=60 {
        steady.overflowed(at(second));
        assert!(!steady.fire(at(second)) || second == 60, "{second}");
    }
    assert_eq!(steady.at, Some(at(70)), "one more after they stop");
    steady.overflowed(at(200));
    assert_eq!(steady.window, RESCAN_FIRST, "reset after a quiet while");
}

#[tokio::test]
async fn a_deleted_folder_is_watched_again_when_it_comes_back() {
    let (dir, root) = scratch();
    let watches = Watches::new();
    let mut subscription = watches.subscribe(&root).await.unwrap();
    warm_up(&mut subscription, &root).await;
    let inside = format!("{root}/a.ts");
    assert!(!watches.is_path_pruned(&root, &inside));
    assert!(watches.is_path_pruned(&root, &format!("{root}/.git/HEAD")));
    assert!(watches.is_path_pruned(&root, &root) && watches.is_path_pruned(&root, "/elsewhere/a"));
    assert!(watches.is_path_pruned("/not/watched", "/not/watched/a"));

    std::fs::remove_dir_all(dir.path()).unwrap();
    until(&mut subscription, |e| {
        e.kind == Kind::Delete && e.absolute_path == root
    })
    .await;
    assert!(
        watches.is_path_pruned(&root, &inside),
        "nothing comes while it is gone"
    );
    std::fs::create_dir(&root).unwrap();
    let seen = until(&mut subscription, is(Kind::Create, root.clone(), true)).await;
    assert!(!watches.is_path_pruned(&root, &inside));
    std::fs::write(&inside, "").unwrap();
    let seen = [
        seen,
        until(&mut subscription, |e| e.absolute_path == inside).await,
    ]
    .concat();
    assert!(
        seen.iter().all(|e| !e.absolute_path.contains(PROBE_PREFIX)),
        "{seen:#?}"
    );
    let probes = std::fs::read_dir(&root).unwrap().flatten();
    assert!(
        probes
            .into_iter()
            .all(|e| !e.file_name().to_string_lossy().starts_with(PROBE_PREFIX))
    );
}

#[tokio::test]
async fn a_probe_is_removed_when_the_last_subscriber_leaves_while_it_waits() {
    let (dir, root) = scratch();
    let watches = Watches::new();
    let mut subscription = watches.subscribe(&root).await.unwrap();
    warm_up(&mut subscription, &root).await;
    std::fs::remove_dir_all(dir.path()).unwrap();
    until(&mut subscription, |e| {
        e.kind == Kind::Delete && e.absolute_path == root
    })
    .await;
    std::fs::create_dir(&root).unwrap();
    let probe = || {
        std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with(PROBE_PREFIX))
            .map(|e| e.path())
    };
    let written = loop {
        if let Some(path) = probe() {
            break path;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    };
    drop(subscription);
    for _ in 0..200 {
        if !written.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the probe stayed: {}", written.display());
}
