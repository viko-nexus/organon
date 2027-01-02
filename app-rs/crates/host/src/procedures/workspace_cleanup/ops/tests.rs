use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use serde_json::json;

use super::*;
use crate::procedures::workspace_cleanup::tests::{git, repo};

fn env() -> Env {
    std::env::vars().collect()
}

fn s(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A repository at `<dir>/main` with a worktree on branch `feat` at `wt`.
fn with_worktree(dir: &Path, wt: &Path) -> std::path::PathBuf {
    let main = dir.join("main");
    repo(&main);
    std::fs::create_dir_all(wt.parent().expect("parent")).expect("dir");
    git(&main, &["worktree", "add", "-q", "-b", "feat", &s(wt)]);
    main
}

fn project(name: &str, base_dir: Option<&Path>, home: &Path) -> ProjectRoot {
    ProjectRoot {
        project_id: "p1".into(),
        project_name: name.into(),
        base_dir: base_dir.map(s),
        app_home: s(home),
    }
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
}

#[tokio::test]
async fn remove_worktree_removes_a_registered_worktree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let wt = dir.path().join("wt");
    let main = with_worktree(dir.path(), &wt);
    std::fs::write(wt.join("dirty.txt"), "x").expect("write");
    let removed = remove_worktree(&env(), &s(&main), &s(&wt), true).await;
    assert_eq!(
        removed,
        Ok(Removed {
            still_registered: false,
            remove_error: None
        })
    );
    assert_eq!(js::is_missing_entry(&wt), Some(true));
}

#[tokio::test]
async fn remove_worktree_without_force_keeps_a_dirty_worktree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let wt = dir.path().join("wt");
    let main = with_worktree(dir.path(), &wt);
    std::fs::write(wt.join("dirty.txt"), "x").expect("write");
    let removed = remove_worktree(&env(), &s(&main), &s(&wt), false)
        .await
        .expect("listed");
    assert!(removed.still_registered);
    assert!(
        removed
            .remove_error
            .is_some_and(|e| e.starts_with("fatal:") && e == js::trim(&e))
    );
}

#[tokio::test]
async fn remove_worktree_unregisters_a_folder_already_gone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let wt = dir.path().join("wt");
    let main = with_worktree(dir.path(), &wt);
    std::fs::remove_dir_all(&wt).expect("rm");
    let removed = remove_worktree(&env(), &s(&main), &s(&wt), true)
        .await
        .expect("listed");
    assert!(!removed.still_registered, "{removed:?}");
}

#[tokio::test]
async fn remove_worktree_fails_when_the_list_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Not a repository: both git calls fail, and the list's failure is the task's.
    let removed = remove_worktree(&env(), &s(dir.path()), &s(&dir.path().join("x")), true).await;
    assert!(removed.is_err_and(|e| e.contains("not a git repository")));
}

#[tokio::test]
async fn an_unregistered_folder_left_behind_is_removed_by_the_fallback() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let wt = home.join("worktrees/proj/feat");
    let main = with_worktree(dir.path(), &wt);
    // A read-only directory (as `go mod download` leaves them) stops git's delete partway.
    let locked = wt.join("cache/mod");
    std::fs::create_dir_all(&locked).expect("dir");
    std::fs::write(locked.join("f.txt"), "x").expect("write");
    set_mode(&locked, 0o555);
    let removed = remove_worktree(&env(), &s(&main), &s(&wt), true)
        .await
        .expect("listed");
    assert!(!removed.still_registered);
    assert!(removed.remove_error.is_some());
    assert_eq!(js::is_missing_entry(&wt), Some(false));
    // The saga's guard, then the tree removal with its chmod pass.
    assert_eq!(
        remove_tree_inside_project_root(&s(&wt), project("proj", None, &home)).await,
        Deleted::Removed
    );
    assert_eq!(js::is_missing_entry(&wt), Some(true));
}

#[tokio::test]
async fn a_read_only_directory_needs_the_chmod_pass() {
    let dir = tempfile::tempdir().expect("tempdir");
    let tree = dir.path().join("tree");
    let locked = tree.join("a/b");
    std::fs::create_dir_all(&locked).expect("dir");
    std::fs::write(locked.join("f.txt"), "x").expect("write");
    // A link out of the tree is removed, never followed or chmodded.
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("dir");
    std::fs::write(outside.join("keep.txt"), "k").expect("write");
    set_mode(&outside, 0o555);
    symlink(&outside, tree.join("a/link")).expect("link");
    set_mode(&locked, 0o555);
    // The plain `rm -rf` the session branch uses reports it.
    assert!(rm_rf(&tree).is_err());
    assert!(remove_directory_tree(&tree).is_ok());
    assert_eq!(js::is_missing_entry(&tree), Some(true));
    assert!(outside.join("keep.txt").exists());
    let mode = std::fs::metadata(&outside)
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o555);
    set_mode(&outside, 0o755);
    // Missing is no error.
    assert!(rm_rf(&tree).is_ok());
    assert!(remove_directory_tree(&tree).is_ok());
}

#[tokio::test]
async fn delete_branch_reports_present_absent_and_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let wt = dir.path().join("wt");
    let main = with_worktree(dir.path(), &wt);
    let (env, main) = (env(), s(&main));
    // Checked out in the worktree: git refuses, and the saga warns with git's text.
    assert!(
        delete_branch(&env, &main, "feat")
            .await
            .is_err_and(|e| e.contains("feat"))
    );
    git(Path::new(&main), &["branch", "other"]);
    assert_eq!(delete_branch(&env, &main, "other").await, Ok(true));
    assert_eq!(delete_branch(&env, &main, "other").await, Ok(false));
}

#[test]
fn the_sessions_root_guard_refuses_anything_outside() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let sessions = home.join("sessions");
    std::fs::create_dir_all(sessions.join("s1")).expect("dir");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("dir");
    symlink(&outside, sessions.join("evil")).expect("link");
    let inside = |p: &Path| is_inside_sessions_root(&s(p), &s(&home));
    assert!(inside(&sessions.join("s1")));
    assert!(!inside(&sessions));
    assert!(!inside(&sessions.join("evil")));
    assert!(!inside(&sessions.join("evil/x")));
    assert!(!inside(&sessions.join("../x")));
    assert!(!inside(&outside));
    assert!(!inside(&dir.path().join("sessions-other/s1")));
}

/// A home reached through a link, with the base and the worktree not made yet (F-A).
#[test]
fn canonical_guard_takes_a_linked_home_with_missing_levels() {
    let dir = tempfile::tempdir().expect("tempdir");
    let real_home = dir.path().join("real-home");
    std::fs::create_dir_all(&real_home).expect("dir");
    let home = dir.path().join("home");
    symlink(&real_home, &home).expect("link");
    let root = project("My Repo", None, &home);
    let inside = |p: &Path| is_inside_project_worktrees_root(&s(p), &root);
    // `worktrees`, `My Repo` and `feat/deep` are all missing.
    assert!(inside(&home.join("worktrees/My Repo/feat")));
    assert!(inside(&home.join("worktrees/My Repo/feat/deep")));
    assert!(inside(&real_home.join("worktrees/My Repo/feat")));
    assert!(!inside(&home.join("worktrees/My Repo")));
    assert!(!inside(&home.join("worktrees/Other/feat")));
}

#[test]
fn canonical_guard_refuses_a_link_out_under_missing_levels() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("dir");
    let repo = home.join("worktrees/My Repo");
    std::fs::create_dir_all(&repo).expect("dir");
    symlink(&outside, repo.join("escape")).expect("link");
    symlink(dir.path().join("absent"), repo.join("dangling")).expect("link");
    let root = project("My Repo", None, &home);
    let inside = |p: &Path| is_inside_project_worktrees_root(&s(p), &root);
    assert!(!inside(&repo.join("escape/a/b")));
    assert!(!inside(&repo.join("dangling/a/b")));
    assert!(!inside(&repo.join("dangling")));
    assert!(inside(&repo.join("feat/a/b")));
}

#[test]
fn the_worktrees_root_guard_takes_only_the_project_folders() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let base = home.join("worktrees");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("x")).expect("dir");
    // The saga asks only about folders still on disk.
    std::fs::create_dir_all(base.join("My Repo")).expect("dir");
    std::fs::create_dir_all(base.join("My Repo-p1234567/feat")).expect("dir");
    symlink(&outside, base.join("My Repo/link")).expect("link");
    // A project folder that is a link out of the base cannot widen it.
    symlink(&outside, base.join("p1234567890")).expect("link");
    let id = "p1234567890";
    let inside = |p: &Path, name: &str, base_dir: Option<&str>| {
        let root = ProjectRoot {
            project_id: id.into(),
            project_name: name.into(),
            base_dir: base_dir.map(Into::into),
            app_home: s(&home),
        };
        is_inside_project_worktrees_root(&s(p), &root)
    };
    assert!(inside(&base.join("My Repo/feat"), "My Repo", None));
    assert!(inside(&base.join("My Repo-p1234567/feat"), "My Repo", None));
    assert!(!inside(&base.join("My Repo"), "My Repo", None));
    assert!(!inside(&base.join("My Repo/link"), "My Repo", None));
    assert!(!inside(&base.join("My Repo/link/x"), "My Repo", None));
    assert!(!inside(&base.join("p1234567890/x"), "My Repo", None));
    assert!(!inside(
        &base.join("My Repo/../other/feat"),
        "My Repo",
        None
    ));
    assert!(!inside(&base.join("Other/feat"), "My Repo", None));
    assert!(!inside(&outside.join("x"), "My Repo", None));
    // The project's own base, instead of the host's.
    let custom = dir.path().join("custom");
    std::fs::create_dir_all(custom.join("My Repo/feat")).expect("dir");
    assert!(inside(
        &custom.join("My Repo/feat"),
        "My Repo",
        Some(&s(&custom))
    ));
    assert!(!inside(
        &base.join("My Repo/feat"),
        "My Repo",
        Some(&s(&custom))
    ));
    // A relative or empty base, or a relative path, is never resolved against this host's folder.
    assert!(!inside(
        &base.join("My Repo/feat"),
        "My Repo",
        Some("worktrees")
    ));
    assert!(!inside(&base.join("My Repo/feat"), "My Repo", Some("")));
    assert!(!inside(Path::new("My Repo/feat"), "My Repo", None));
}

#[test]
fn folder_names_follow_to_folder_name() {
    assert_eq!(folder_name("My Repo"), "My Repo");
    assert_eq!(folder_name("a/b:c*"), "a-b-c-");
    assert_eq!(folder_name("  a \u{a0}\u{3000} b  "), "a b");
    assert_eq!(folder_name("a\tb"), "a-b");
    assert_eq!(folder_name("..hidden.."), "hidden");
    assert_eq!(folder_name("CON"), "_CON");
    assert_eq!(folder_name("lpt1.txt"), "_lpt1.txt");
    assert_eq!(folder_name("console"), "console");
    assert_eq!(folder_name("e\u{301}"), "\u{e9}");
    assert_eq!(folder_name(&"x".repeat(90)), "x".repeat(80));
    // A pair split by the cut leaves a half that Node writes as U+FFFD.
    let split = format!("{}\u{1F600}", "x".repeat(79));
    assert_eq!(folder_name(&split), format!("{}\u{FFFD}", "x".repeat(79)));
    let whole = format!("{}\u{1F600}", "x".repeat(78));
    assert_eq!(folder_name(&whole), whole);
    assert_eq!(folder_candidates("abcdefghij", ".."), vec!["abcdefghij"]);
    assert_eq!(
        folder_candidates("abcdefghij", "R"),
        vec!["R", "R-abcdefgh", "abcdefghij"]
    );
}

#[test]
fn a_dangling_link_is_missing_only_when_followed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let link = dir.path().join("link");
    symlink(dir.path().join("absent"), &link).expect("link");
    assert_eq!(js::is_missing_path(&link), Some(true));
    assert_eq!(js::is_missing_entry(&link), Some(false));
    assert_eq!(js::is_missing_entry(&dir.path().join("nope")), Some(true));
}

fn db(sql: &str) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory().expect("db");
    conn.execute_batch(sql).expect("schema");
    conn
}

#[test]
fn the_archive_reason_is_merged_only_for_a_merged_pull_request() {
    let conn = db(
        "create table pull_requests (id text primary key, state text);
         insert into pull_requests values ('m', 'merged'), ('o', 'open'), ('n', null);",
    );
    assert_eq!(archive_reason(&conn, Some("m")), "merged");
    assert_eq!(archive_reason(&conn, Some("o")), "deleted");
    assert_eq!(archive_reason(&conn, Some("n")), "deleted");
    assert_eq!(archive_reason(&conn, Some("gone")), "deleted");
    assert_eq!(archive_reason(&conn, Some("")), "deleted");
    assert_eq!(archive_reason(&conn, None), "deleted");
    // A failed read never blocks the delete.
    assert_eq!(archive_reason(&db(""), Some("m")), "deleted");
}

#[test]
fn a_profile_is_shared_while_a_live_workspace_has_the_name() {
    let conn = db(
        "create table workspaces (id text primary key, name text, archived_at integer);
         insert into workspaces values ('a', 'ws', null), ('b', ' ws ', null),
             ('c', 'solo', null), ('d', 'old', 1), ('e', 'old', null), ('f', null, null);",
    );
    assert!(shares_profile_with_live_workspace(&conn, "a", "ws"));
    assert!(!shares_profile_with_live_workspace(&conn, "c", "solo"));
    // Archived rows do not count.
    assert!(!shares_profile_with_live_workspace(&conn, "e", "old"));
    assert!(!shares_profile_with_live_workspace(&conn, "a", "  "));
    // A failed read counts as shared.
    assert!(shares_profile_with_live_workspace(&db(""), "a", "ws"));
}

#[test]
fn the_host_base_dir_is_read_without_a_first_run_insert() {
    let conn = db("create table host_settings (id integer primary key, worktree_base_dir text);");
    assert_eq!(host_worktree_base_dir(&conn), Ok(None));
    conn.execute_batch("insert into host_settings values (1, null)")
        .expect("row");
    assert_eq!(host_worktree_base_dir(&conn), Ok(Some(None)));
    conn.execute_batch("update host_settings set worktree_base_dir = '/w'")
        .expect("row");
    assert_eq!(host_worktree_base_dir(&conn), Ok(Some(Some("/w".into()))));
}

#[test]
fn teardown_warnings_read_as_the_original_writes_them() {
    let failed = |v: Value| teardown_warning(&v);
    assert_eq!(
        failed(
            json!({"status":"failed","exitCode":2,"signal":null,"timedOut":false,
                      "outputTail":"\u{1b}[31mboom\u{1b}[0m\r\n"})
        ),
        "Teardown script failed (exit code 2): boom"
    );
    assert_eq!(
        failed(
            json!({"status":"failed","exitCode":null,"signal":null,"timedOut":true,
                      "outputTail":"x\n[teardown timed out after 60000ms]\n"})
        ),
        "Teardown script failed (timed out): x\n[teardown timed out after 60000ms]"
    );
    assert_eq!(
        failed(
            json!({"status":"failed","exitCode":null,"signal":"SIGTERM","timedOut":false,
                      "outputTail":"  "})
        ),
        "Teardown script failed (signal SIGTERM)"
    );
    assert_eq!(
        failed(
            json!({"status":"failed","exitCode":null,"signal":null,"timedOut":false,
                      "outputTail":""})
        ),
        "Teardown script failed (unknown failure)"
    );
}

#[tokio::test]
async fn dev_app_profiles_go_unless_the_running_app_holds_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let data = dir.path();
    let by_id = data.join(profile_dir_name(Some(" w1 "), None).expect("id dir"));
    assert_eq!(
        profile_dir_name(Some("w1"), Some("x")).as_deref(),
        by_id.file_name().and_then(|n| n.to_str())
    );
    let by_name = data.join("Organon (ws)");
    for d in [&by_id, &by_name] {
        std::fs::create_dir_all(d).expect("dir");
    }
    remove_dev_app_profile(s(data), Some("w1".into()), None).await;
    remove_dev_app_profile(s(data), None, Some(" ws ".into())).await;
    assert!(!by_id.exists() && !by_name.exists());
    // Held by a live process (this one), or by a lock that cannot be read: kept.
    let held = data.join("Organon (live)");
    std::fs::create_dir_all(&held).expect("dir");
    symlink(
        format!("host-{}", std::process::id()),
        held.join("SingletonLock"),
    )
    .expect("lock");
    remove_dev_app_profile(s(data), None, Some("live".into())).await;
    assert!(held.exists());
    let odd = data.join("Organon (odd)");
    std::fs::create_dir_all(&odd).expect("dir");
    symlink("host-0x10", odd.join("SingletonLock")).expect("lock");
    remove_dev_app_profile(s(data), None, Some("odd".into())).await;
    assert!(odd.exists());
    // A pid past 32 bits is not held, as `process.kill` throws a type error for it.
    let big = data.join("Organon (big)");
    std::fs::create_dir_all(&big).expect("dir");
    symlink("host-99999999999", big.join("SingletonLock")).expect("lock");
    remove_dev_app_profile(s(data), None, Some("big".into())).await;
    assert!(!big.exists());
    // Too many digits for a finite number: held, as `Number.isInteger(Infinity)` is false.
    let huge = data.join("Organon (huge)");
    std::fs::create_dir_all(&huge).expect("dir");
    symlink(
        format!("host-{}", "9".repeat(400)),
        huge.join("SingletonLock"),
    )
    .expect("lock");
    remove_dev_app_profile(s(data), None, Some("huge".into())).await;
    assert!(huge.exists());
    // Nothing to name, or a name that is not one segment.
    assert_eq!(profile_dir_name(None, Some("  ")), None);
    assert_eq!(profile_dir_name(Some(" "), None), None);
    assert_eq!(profile_dir_name(None, Some("a/b")), None);
}

#[tokio::test]
async fn the_remove_limit_names_its_phase() {
    let dir = tempfile::tempdir().expect("tempdir");
    let late = remove_worktree_within(&env(), &s(dir.path()), &s(dir.path()), true, Duration::ZERO)
        .await
        .expect_err("timed out");
    let phase = late
        .strip_prefix("[host-worker] Task \"git/removeWorktree\" timed out after 0ms in phase \"")
        .and_then(|rest| rest.strip_suffix('"'));
    assert!(
        matches!(
            phase,
            Some("resolve-path" | "worktree-remove" | "worktree-list")
        ),
        "{late}"
    );
}

#[test]
fn a_top_level_link_is_removed_and_its_target_kept() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("target");
    std::fs::create_dir_all(target.join("inner")).expect("dir");
    std::fs::write(target.join("inner/keep.txt"), "k").expect("write");
    let deletes: [fn(&Path) -> io::Result<()>; 2] = [rm_rf, remove_directory_tree];
    for (i, delete) in deletes.into_iter().enumerate() {
        let link = dir.path().join(format!("link{i}"));
        symlink(&target, &link).expect("link");
        assert!(delete(&link).is_ok());
        assert_eq!(js::is_missing_entry(&link), Some(true));
        assert!(target.join("inner/keep.txt").exists());
    }
}

#[test]
fn the_chmod_pass_skips_a_linked_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("target");
    std::fs::create_dir_all(target.join("inner")).expect("dir");
    set_mode(&target.join("inner"), 0o555);
    set_mode(&target, 0o555);
    let link = dir.path().join("link");
    symlink(&target, &link).expect("link");
    let mode = |p: &Path| std::fs::metadata(p).expect("meta").permissions().mode() & 0o777;
    restore_owner_access(rustix::fs::CWD, &link);
    assert_eq!(mode(&target), 0o555);
    assert_eq!(mode(&target.join("inner")), 0o555);
    // The real directory gets its owner access back, all the way down.
    restore_owner_access(rustix::fs::CWD, &target);
    assert_eq!(mode(&target), 0o755);
    assert_eq!(mode(&target.join("inner")), 0o755);
}

/// `<root>/feat/escape/../victim` folds to `<root>/feat/victim`, inside, but the kernel takes
/// `escape/..` as the link target's parent: `rm -rf` would delete `<dir>/victim`.
#[tokio::test]
async fn the_guarded_deletes_refuse_dot_dot_after_a_link() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let feat = home.join("worktrees/proj/feat");
    std::fs::create_dir_all(&feat).expect("dir");
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).expect("dir");
    symlink(&out, feat.join("escape")).expect("link");
    let victim = dir.path().join("victim");
    std::fs::create_dir_all(victim.join("keep")).expect("dir");
    let path = format!("{}/escape/../victim", s(&feat));
    assert_eq!(
        remove_inside_project_root(&path, project("proj", None, &home)).await,
        Deleted::OutsideRoot
    );
    assert_eq!(
        remove_tree_inside_project_root(&path, project("proj", None, &home)).await,
        Deleted::OutsideRoot
    );
    let sessions = home.join("sessions/s1");
    std::fs::create_dir_all(&sessions).expect("dir");
    symlink(&out, sessions.join("escape")).expect("link");
    let session_path = format!("{}/escape/../victim", s(&sessions));
    assert_eq!(
        remove_inside_sessions_root(&session_path, &s(&home)).await,
        Deleted::OutsideRoot
    );
    assert!(victim.join("keep").is_dir());
    assert!(feat.join("escape").exists());
}

#[tokio::test]
async fn the_guarded_deletes_leave_outside_paths_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("dir");
    let session = home.join("sessions/s1");
    std::fs::create_dir_all(&session).expect("dir");
    let app_home = s(&home);
    assert_eq!(
        remove_inside_sessions_root(&s(&outside), &app_home).await,
        Deleted::OutsideRoot
    );
    assert_eq!(
        remove_inside_project_root(&s(&outside), project("proj", None, &home)).await,
        Deleted::OutsideRoot
    );
    assert_eq!(
        remove_tree_inside_project_root(&s(&outside), project("proj", None, &home)).await,
        Deleted::OutsideRoot
    );
    assert!(outside.exists());
    assert_eq!(
        remove_inside_sessions_root(&s(&session), &app_home).await,
        Deleted::Removed
    );
    assert!(!session.exists());
    let wt = home.join("worktrees/proj/feat");
    std::fs::create_dir_all(&wt).expect("dir");
    assert_eq!(
        remove_inside_project_root(&s(&wt), project("proj", None, &home)).await,
        Deleted::Removed
    );
    assert!(!wt.exists());
}
