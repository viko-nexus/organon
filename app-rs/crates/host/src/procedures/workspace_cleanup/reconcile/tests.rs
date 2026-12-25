use std::path::Path;

use rusqlite::params;

use super::*;

fn head(dir: &Path, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("HEAD"), text).unwrap();
}

#[test]
fn head_is_read_from_a_git_folder_or_a_gitdir_pointer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // A main checkout: `.git` is the folder.
    let main = root.join("main");
    head(&main.join(".git"), "ref: refs/heads/main\n");
    assert_eq!(
        read_checked_out_branch(&main).unwrap().as_deref(),
        Some("main")
    );

    // A linked worktree with a relative pointer, after another line.
    let rel = root.join("rel");
    std::fs::create_dir_all(&rel).unwrap();
    head(&root.join("gd/rel"), "ref: refs/heads/feat/a\n");
    std::fs::write(rel.join(".git"), "x\r\ngitdir: ../gd/rel\r\n").unwrap();
    assert_eq!(
        read_checked_out_branch(&rel).unwrap().as_deref(),
        Some("feat/a")
    );

    // An absolute pointer.
    let abs = root.join("abs");
    std::fs::create_dir_all(&abs).unwrap();
    head(&root.join("gd/abs"), "ref: refs/heads/b\n");
    let pointer = format!("gitdir: {}\n", root.join("gd/abs").display());
    std::fs::write(abs.join(".git"), pointer).unwrap();
    assert_eq!(read_checked_out_branch(&abs).unwrap().as_deref(), Some("b"));

    // Detached HEAD, a pointer-less `.git` file, and no `.git` at all.
    let detached = root.join("detached");
    head(
        &detached.join(".git"),
        "0123456789abcdef0123456789abcdef01234567\n",
    );
    assert_eq!(read_checked_out_branch(&detached).unwrap(), None);
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(empty.join(".git"), "gitdir: \n").unwrap();
    assert_eq!(read_checked_out_branch(&empty).unwrap(), None);
    assert!(read_checked_out_branch(&root.join("none")).is_err());
    // A pointer to a missing folder is a read error.
    let broken = root.join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join(".git"), "gitdir: ../gone\n").unwrap();
    assert!(read_checked_out_branch(&broken).is_err());
}

fn tombstone(id: &str, path: &Path, branch: &str, archived_at: i64) -> Tombstone {
    Tombstone {
        id: id.into(),
        worktree_path: path.to_string_lossy().into_owned(),
        branch: branch.into(),
        archived_at,
    }
}

#[test]
fn stranded_needs_the_folder_and_no_live_owner() {
    let rows = vec![
        tombstone("gone", Path::new("/gone"), "a", 1),
        tombstone("owned", Path::new("/owned"), "b", 1),
        tombstone("stranded", Path::new("/stranded"), "c", 1),
    ];
    let live = HashSet::from(["/owned".to_owned()]);
    let kept = select_stranded(rows, &live, |path| path != "/gone");
    assert_eq!(
        kept.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["stranded"]
    );
}

#[test]
fn a_newer_folder_or_another_branch_is_not_the_same_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let wt = dir.path().join("wt");
    head(&wt.join(".git"), "ref: refs/heads/feat\n");
    let later = i64::MAX / 2;
    assert!(is_same_worktree(&tombstone("w", &wt, "feat", later)));
    // Made after the archive: a reused path.
    assert!(!is_same_worktree(&tombstone("w", &wt, "feat", 1)));
    // On another branch.
    assert!(!is_same_worktree(&tombstone("w", &wt, "other", later)));
    // Unreadable.
    let missing = dir.path().join("missing");
    assert!(!is_same_worktree(&tombstone("w", &missing, "feat", later)));
}

/// A migrated host database in `dir`.
fn db(dir: &Path) -> rusqlite::Connection {
    let path = dir.join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&path, &migrations, None, 1).unwrap();
    rusqlite::Connection::open(path).unwrap()
}

#[test]
fn tombstones_skip_deleted_projects_and_branchless_rows() {
    let dir = tempfile::tempdir().unwrap();
    let conn = db(dir.path());
    conn.execute(
        "insert into projects (id, repo_path, deleted_at, created_at)
         values ('p', '/r', null, 1), ('gone', '/g', 5, 1)",
        [],
    )
    .unwrap();
    type Row<'a> = (
        &'a str,
        Option<&'a str>,
        &'a str,
        Option<&'a str>,
        Option<i64>,
    );
    let rows: [Row; 5] = [
        ("a", Some("p"), "/a", Some("feat"), Some(7)),
        ("live", Some("p"), "/live", Some("x"), None),
        ("soft", Some("gone"), "/soft", Some("y"), Some(7)),
        ("nobranch", Some("p"), "/nob", None, Some(7)),
        ("orphan", None, "/orphan", Some("z"), Some(8)),
    ];
    for (id, project, path, branch, archived) in rows {
        conn.execute(
            "insert into workspaces (id, project_id, worktree_path, branch, type, archived_at,
               created_at, updated_at) values (?1, ?2, ?3, ?4, 'worktree', ?5, 1, 1)",
            params![id, project, path, branch, archived],
        )
        .unwrap();
    }
    let (archived, live) = tombstones(&conn).unwrap();
    let mut ids: Vec<_> = archived.iter().map(|r| r.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["a", "orphan"]);
    assert_eq!(
        archived.iter().find(|r| r.id == "a").unwrap().archived_at,
        7
    );
    assert_eq!(live, HashSet::from(["/live".to_owned()]));

    // The re-check before each destroy.
    assert!(live_owner(&conn, "/live").unwrap());
    assert!(!live_owner(&conn, "/a").unwrap());
    conn.execute(
        "insert into workspaces (id, project_id, worktree_path, branch, type, created_at,
           updated_at) values ('again', 'p', '/a', 'feat', 'worktree', 1, 1)",
        [],
    )
    .unwrap();
    assert!(live_owner(&conn, "/a").unwrap());
}

#[tokio::test]
async fn switched_off_or_without_a_bridge_it_does_nothing() {
    // No database, no bridge, no flag: it returns at once, never waiting for the original.
    let ctx = super::super::super::tests::ctx(&[("ORGANON_NEXT_WORKSPACE_CLEANUP", "1")]);
    tokio::time::timeout(std::time::Duration::from_secs(1), run(ctx))
        .await
        .expect("returned");
}
