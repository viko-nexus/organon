//! Access to the host database: read-only connections, and the write connection the ported
//! write procedures use (wave 2). Point the host at a copy of Organon's `host.db`, never the
//! live file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::git::{WorkspaceRefs, WorkspaceUpstream};

#[derive(Debug, Clone, Serialize)]
pub struct Workspace {
    pub id: String,
    pub project_id: Option<String>,
    pub worktree_path: PathBuf,
    pub name: String,
    pub kind: String,
    /// What Organon last wrote for this workspace's refs.
    pub stored_refs: WorkspaceRefs,
}

impl Workspace {
    /// Session workspaces have no project; the PR sweep skips them.
    pub fn is_session(&self) -> bool {
        self.project_id.is_none()
    }
}

pub fn open_read_only(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {}", path.display()))
}

/// Opens the host database for writing with the pragmas host-service sets (db/db.ts): WAL, a
/// 5 s busy timeout, and foreign keys on. The file must exist: the original creates and
/// migrates it, so a missing file is an error here, not a new empty database.
pub fn open_read_write(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {} for writing", path.display()))?;
    // The busy timeout first: switching to WAL may wait for another connection.
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    let mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    anyhow::ensure!(
        mode.eq_ignore_ascii_case("wal"),
        "journal_mode is {mode}, not wal"
    );
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

/// FSEvents reports real paths, so a stored path through a symlink would never match.
fn resolve(path: PathBuf) -> PathBuf {
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// Workspaces that are not archived, as the host sees them.
pub fn live_workspaces(conn: &Connection) -> Result<Vec<Workspace>> {
    let mut statement = conn.prepare(
        "select id, project_id, worktree_path, name, type, branch, head_sha,
                upstream_owner, upstream_repo, upstream_branch
           from workspaces
          where archived_at is null
          order by created_at",
    )?;
    let rows = statement.query_map([], |row| {
        // Null for a workspace on a folder without git (D-77).
        let branch: Option<String> = row.get(5)?;
        let owner: Option<String> = row.get(7)?;
        let repo: Option<String> = row.get(8)?;
        let upstream_branch: Option<String> = row.get(9)?;
        let upstream = match (owner, repo, upstream_branch) {
            (Some(owner), Some(name), Some(branch)) => Some(WorkspaceUpstream {
                owner,
                name,
                branch,
            }),
            _ => None,
        };
        Ok(Workspace {
            id: row.get(0)?,
            project_id: row.get(1)?,
            worktree_path: resolve(PathBuf::from(row.get::<_, String>(2)?)),
            name: row.get(3)?,
            kind: row.get(4)?,
            stored_refs: WorkspaceRefs {
                branch: branch.filter(|b| !b.is_empty()),
                head_sha: row.get(6)?,
                upstream,
            },
        })
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_live_workspaces_with_their_stored_refs() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("host.db");
        {
            let conn = Connection::open(&path)?;
            conn.execute_batch(
                "create table workspaces (
                    id text primary key, project_id text, worktree_path text not null,
                    branch text, head_sha text, upstream_owner text,
                    upstream_repo text, upstream_branch text, name text not null default '',
                    type text not null default 'worktree', created_at integer not null,
                    archived_at integer);
                 insert into workspaces values
                    ('a', 'p', '/w/a', 'main', 'abc', 'acme', 'foo', 'main', 'A', 'local', 1, null),
                    ('b', null, '/w/b', 'x', null, null, null, null, 'B', 'session', 2, null),
                    ('c', 'p', '/w/c', 'y', null, null, null, null, 'C', 'worktree', 3, 99),
                    ('d', 'q', '/w/d', null, null, null, null, null, 'D', 'local', 4, null);",
            )?;
        }
        let workspaces = live_workspaces(&open_read_only(&path)?)?;
        assert_eq!(
            workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "d"]
        );
        assert!(workspaces[1].is_session());
        assert_eq!(workspaces[2].stored_refs.branch, None);
        assert_eq!(
            workspaces[0].stored_refs.upstream,
            Some(WorkspaceUpstream {
                owner: "acme".into(),
                name: "foo".into(),
                branch: "main".into()
            })
        );
        Ok(())
    }

    #[test]
    fn the_write_connection_sets_the_pragmas_host_service_sets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("host.db");
        Connection::open(&path)?.execute_batch("create table t (id integer primary key)")?;
        let conn = open_read_write(&path)?;
        let mode: String = conn.query_row("pragma journal_mode", [], |r| r.get(0))?;
        let busy: i64 = conn.query_row("pragma busy_timeout", [], |r| r.get(0))?;
        let keys: i64 = conn.query_row("pragma foreign_keys", [], |r| r.get(0))?;
        assert_eq!((mode.as_str(), busy, keys), ("wal", 5000, 1));
        Ok(())
    }

    #[test]
    fn the_write_connection_never_creates_a_database() {
        let dir = tempfile::tempdir().ok();
        let path = dir.as_ref().map(|d| d.path().join("missing.db"));
        assert!(path.as_deref().is_some_and(|p| open_read_write(p).is_err()));
        assert!(path.is_some_and(|p| !p.exists()));
    }

    #[test]
    fn worktree_paths_are_resolved_through_symlinks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let real = dir.path().join("real");
        std::fs::create_dir(&real)?;
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link)?;
        let path = dir.path().join("host.db");
        {
            let conn = Connection::open(&path)?;
            conn.execute_batch(
                "create table workspaces (
                    id text primary key, project_id text, worktree_path text not null,
                    branch text not null, head_sha text, upstream_owner text,
                    upstream_repo text, upstream_branch text, name text not null default '',
                    type text not null default 'worktree', created_at integer not null,
                    archived_at integer);",
            )?;
            conn.execute(
                "insert into workspaces (id, project_id, worktree_path, branch, created_at)
                 values ('a', 'p', ?1, 'main', 1), ('gone', 'p', '/no/such/dir', 'main', 2)",
                [link.to_str().unwrap_or_default()],
            )?;
        }
        let workspaces = live_workspaces(&open_read_only(&path)?)?;
        assert_eq!(workspaces[0].worktree_path, real.canonicalize()?);
        assert_eq!(workspaces[1].worktree_path, PathBuf::from("/no/such/dir"));
        Ok(())
    }
}
