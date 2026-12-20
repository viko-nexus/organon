use std::path::Path;

use axum::http::StatusCode;
use serde_json::{Value, json};

use super::super::tests::{git, repo};
use super::*;

const P1: &str = "0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c01";
const P2: &str = "0b0e4a04-6a5b-4c55-9d43-5b8a2b5f0c02";
const DAY: i64 = 24 * 60 * 60 * 1000;

struct Host {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    ctx: Ctx,
    seen: crate::bridge::testing::Seen,
}

impl Host {
    fn db(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("host.db")).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

/// A migrated host database, the flag on, and a bridge that records what it is sent.
async fn host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let db = root.join("host.db");
    let migrations =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/host-service/drizzle");
    crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
    let db = db.to_string_lossy().into_owned();
    let mut ctx = super::super::super::tests::ctx(&[
        ("HOST_DB_PATH", &db),
        ("ORGANON_NEXT_WORKSPACE_CLEANUP", "1"),
    ]);
    let (base, seen) = crate::bridge::testing::server(StatusCode::OK).await;
    ctx.bridge = Some(Bridge::new(&base, "s".into(), reqwest::Client::new()));
    Host {
        _dir: dir,
        root,
        ctx,
        seen,
    }
}

/// Project `id` on its own repository with a clean and a dirty worktree, deleted at `deleted_at`.
fn project(host: &Host, id: &str, deleted_at: Option<i64>) -> std::path::PathBuf {
    let repo_dir = host.root.join(id);
    repo(&repo_dir);
    let conn = host.db();
    conn.execute(
        "insert into projects (id, repo_path, deleted_at, created_at) values (?1, ?2, ?3, 1)",
        params![id, repo_dir.to_string_lossy(), deleted_at],
    )
    .unwrap();
    for (name, dirty) in [("clean", false), ("dirty", true)] {
        let path = host.root.join(format!("{id}-{name}"));
        git(
            &repo_dir,
            &["worktree", "add", "-q", "-b", name, &path.to_string_lossy()],
        );
        if dirty {
            std::fs::write(path.join("a.txt"), "changed").unwrap();
        }
        conn.execute(
            "insert into workspaces (id, project_id, worktree_path, branch, archived_at, created_at)
             values (?1, ?2, ?3, ?4, ?5, 1)",
            params![
                format!("{id}-{name}"),
                id,
                path.to_string_lossy(),
                name,
                deleted_at
            ],
        )
        .unwrap();
    }
    conn.execute(
        "insert into workspaces (id, project_id, worktree_path, type, created_at)
         values (?1, ?2, ?3, 'local', 1)",
        params![format!("{id}-local"), id, repo_dir.to_string_lossy()],
    )
    .unwrap();
    conn.execute(
        "insert into tag_folder_settings (scope, tag, updated_at) values (?1, 'x', 1)",
        [id],
    )
    .unwrap();
    repo_dir
}

async fn purged(host: &Host, id: &str) -> Result<Value, Value> {
    let call = Call {
        path: "project.purge".into(),
        input: Some(json!({ "json": { "projectId": id } })),
    };
    match purge(host.ctx.clone(), call).await {
        Answer::Value(output) => Ok(output.json_value()),
        Answer::Error(shape, _) => Err(shape),
        Answer::Original => panic!("went to the original"),
    }
}

#[tokio::test]
async fn purge_refuses_a_live_or_unknown_project() {
    let host = host().await;
    project(&host, P1, None);
    for id in [P1, P2] {
        let refused = purged(&host, id).await.expect_err("refused");
        assert_eq!(refused["data"]["code"], "PRECONDITION_FAILED");
        assert_eq!(
            refused["message"],
            "Only a deleted project can be deleted permanently"
        );
    }
    assert_eq!(host.count("select count(*) from workspaces"), 3);
    assert!(host.root.join(format!("{P1}-clean")).exists());
}

#[tokio::test]
async fn purge_removes_clean_worktrees_and_the_rows() {
    let host = host().await;
    let repo_dir = project(&host, P1, Some(5));
    project(&host, P2, Some(5));
    assert_eq!(purged(&host, P1).await, Ok(json!({ "success": true })));
    assert!(!host.root.join(format!("{P1}-clean")).exists());
    // git refuses a dirty worktree without force; the repository is never touched.
    assert!(host.root.join(format!("{P1}-dirty/a.txt")).exists());
    assert!(repo_dir.join("a.txt").exists());
    let gone = |table: &str, column: &str| {
        host.count(&format!(
            "select count(*) from {table} where {column} = '{P1}'"
        ))
    };
    assert_eq!(gone("projects", "id"), 0);
    assert_eq!(gone("workspaces", "project_id"), 0);
    assert_eq!(gone("tag_folder_settings", "scope"), 0);
    assert_eq!(host.count("select count(*) from workspaces"), 3);
    let seen = host.seen.lock().unwrap().clone();
    assert_eq!(
        seen.last().unwrap().1,
        json!({ "messages": [{ "kind": "tagFolders", "scope": P1, "userId": null }] })
    );
}

#[tokio::test]
async fn the_sweep_purges_only_projects_past_the_restore_window() {
    let host = host().await;
    let now = 100 * DAY;
    project(&host, P1, Some(now - 31 * DAY));
    project(&host, P2, Some(now - 29 * DAY));
    let bridge = host.ctx.bridge.clone().unwrap();
    assert_eq!(purge_expired(&host.ctx, &bridge, now).await, Some(1));
    assert_eq!(host.count("select count(*) from projects"), 1);
    assert_eq!(
        host.count(&format!("select count(*) from projects where id = '{P2}'")),
        1
    );
    assert!(host.root.join(format!("{P2}-clean")).exists());
}

#[tokio::test]
async fn a_project_restored_during_its_purge_is_kept() {
    let host = host().await;
    let repo_dir = project(&host, P1, Some(5));
    let bridge = host.ctx.bridge.clone().unwrap();
    // The read saw deletion time 4; the row says 5, as after a restore and a new delete.
    let repo_text = repo_dir.to_string_lossy().into_owned();
    let kept = purge_project(&host.ctx, &bridge, P1, &repo_text, 4).await;
    assert_eq!(kept, Ok(()));
    // The git step ran; the rows stay.
    assert!(!host.root.join(format!("{P1}-clean")).exists());
    assert_eq!(host.count("select count(*) from projects"), 1);
    assert_eq!(host.count("select count(*) from workspaces"), 3);
    assert!(host.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn purge_keeps_a_worktree_a_live_project_also_uses() {
    let host = host().await;
    project(&host, P1, Some(5));
    project(&host, P2, None);
    let shared = host.root.join(format!("{P1}-clean"));
    host.db()
        .execute(
            "insert into workspaces (id, project_id, worktree_path, branch, created_at)
             values ('shared', ?1, ?2, 'clean', 1)",
            params![P2, shared.to_string_lossy()],
        )
        .unwrap();
    assert_eq!(purged(&host, P1).await, Ok(json!({ "success": true })));
    assert!(shared.exists());
    assert_eq!(
        host.count(&format!("select count(*) from projects where id = '{P1}'")),
        0
    );
    assert_eq!(
        host.count("select count(*) from workspaces where id = 'shared'"),
        1
    );
}
