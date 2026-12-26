//! The two backfills host-service runs at start (app.ts, `runProjectBackfill` and
//! `shareClaudeContextForWorktrees`), here with `next_boot_backfill` (7-8b): a project row
//! that predates host ownership gets its folder's name, and every worktree on disk gets the
//! Claude context its main checkout has but git does not carry.

use rusqlite::params;

use super::Ctx;
use super::workspace_create::{saga::git_env, worktree::share_claude_context};
use crate::bridge::{Change, Message};

/// Once, after the database is migrated, in host-service's order.
pub(crate) async fn run(ctx: Ctx) {
    if !ctx.next_boot_backfill || ctx.db_path.is_none() {
        return;
    }
    ctx.database_ready().await;
    project_names(&ctx).await;
    claude_context(&ctx).await;
}

/// `runProjectBackfill`: each row with the empty-name sentinel gets its folder's basename, then
/// `project:changed` `updated`. Ids of the rows it named.
async fn project_names(ctx: &Ctx) -> Vec<String> {
    let now = super::agent_configs::now_ms();
    let named = super::write_db(ctx, move |tx| {
        let pending: Vec<(String, String)> = tx
            .prepare(r#"select "id", "repo_path" from "projects" where "name" = ''"#)?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut named = Vec::new();
        for (id, repo_path) in &pending {
            // The original's compare-and-set on the sentinel, kept though one transaction holds both.
            let changed = tx.execute(
                r#"update "projects" set "name" = ?1, "updated_at" = ?2 where "id" = ?3 and "name" = ''"#,
                params![crate::js::basename(repo_path), now, id],
            )?;
            if changed > 0 {
                named.push(id.clone());
            }
        }
        Ok((pending.len(), named))
    })
    .await;
    let Some((pending, named)) = named else {
        eprintln!("[host-service] project backfill failed: the database was not written");
        return Vec::new();
    };
    if pending == 0 {
        return named;
    }
    if let Some(bridge) = &ctx.bridge {
        let messages: Vec<Message> = named
            .iter()
            .map(|id| Message::Project {
                project_id: id.clone(),
                change: Change::Updated,
            })
            .collect();
        if let Err(error) = bridge.publish(&messages).await {
            eprintln!("[project-backfill] project:changed was not sent: {error:#}");
        }
    }
    println!("[project-backfill] backfilled {} row(s)", named.len());
    named
}

/// `shareClaudeContextForWorktrees`: each worktree workspace whose folder and main checkout are
/// on disk. Each step skips what is there already, so every start may run it. How many got
/// something.
async fn claude_context(ctx: &Ctx) -> usize {
    let rows = super::read_db(ctx, |conn| {
        conn.prepare(
            r#"select "workspaces"."worktree_path", "projects"."repo_path" from "workspaces"
               inner join "projects" on "workspaces"."project_id" = "projects"."id"
               where "workspaces"."type" = 'worktree'"#,
        )?
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
    })
    .await;
    let Some(rows) = rows else {
        eprintln!("[host-service] Claude context backfill failed: the database was not read");
        return 0;
    };
    let mut shared = 0;
    for (worktree, repo) in rows {
        let on_disk = |path: &str| std::fs::symlink_metadata(path).is_ok();
        if !on_disk(&worktree) || !on_disk(&repo) {
            continue;
        }
        let env = git_env(ctx, &repo).await;
        match share_claude_context(&env, &repo, &worktree).await {
            Ok(done) if !done.copied.is_empty() || done.linked_agent_memory => shared += 1,
            Ok(_) => {}
            Err(error) => eprintln!("[share-claude-context] {worktree} not shared: {error}"),
        }
    }
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_db(dir: &std::path::Path, seed: &str) -> Ctx {
        let path = dir.join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).expect("migrate");
        rusqlite::Connection::open(&path)
            .expect("open")
            .execute_batch(seed)
            .expect("seed");
        let db = path.to_string_lossy().into_owned();
        Ctx::from_env(move |key| (key == "HOST_DB_PATH").then(|| db.clone()))
    }

    fn names(ctx: &Ctx) -> Vec<(String, String)> {
        let conn = rusqlite::Connection::open(ctx.db_path.as_ref().unwrap()).unwrap();
        let mut statement = conn
            .prepare(r#"select "id", "name" from "projects" order by "id""#)
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[tokio::test]
    async fn rows_with_no_name_get_their_folders_name_once() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = scratch_db(
            dir.path(),
            "insert into projects (id, repo_path, name, created_at) values
               ('a', '/repos/alpha/', '', 1), ('b', '/repos/beta', 'Kept', 1);",
        );
        assert_eq!(project_names(&ctx).await, ["a"]);
        assert_eq!(
            names(&ctx),
            [("a".into(), "alpha".into()), ("b".into(), "Kept".into())]
        );
        assert!(
            project_names(&ctx).await.is_empty(),
            "a second start finds none"
        );
    }

    #[tokio::test]
    async fn only_worktrees_on_disk_get_the_claude_context() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().into_owned();
        let repo = format!("{root}/repo");
        let worktree = format!("{root}/wt");
        for folder in [&repo, &worktree] {
            let init = std::process::Command::new("git")
                .args(["init", "-q", folder])
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert!(init.success());
        }
        let local = format!("{root}/local");
        std::fs::create_dir_all(&local).unwrap();
        let ctx = scratch_db(
            dir.path(),
            &format!(
                "insert into projects (id, repo_path, created_at) values ('p', '{repo}', 1);
                 insert into workspaces (id, project_id, worktree_path, branch, type, created_at) values
                   ('w', 'p', '{worktree}', 'a', 'worktree', 1),
                   ('gone', 'p', '{root}/gone', 'b', 'worktree', 1),
                   ('l', 'p', '{local}', 'c', 'local', 1);"
            ),
        );
        assert_eq!(claude_context(&ctx).await, 1);
        let link = format!("{worktree}/.claude/agent-memory-local");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(!std::path::Path::new(&format!("{local}/.claude")).exists());
        assert_eq!(claude_context(&ctx).await, 0, "a second start adds nothing");
    }

    #[tokio::test]
    async fn the_flag_off_runs_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = scratch_db(
            dir.path(),
            "insert into projects (id, repo_path, name, created_at) values ('a', '/r/alpha', '', 1);",
        );
        run(ctx.clone()).await;
        assert_eq!(names(&ctx), [("a".into(), String::new())]);
    }
}
