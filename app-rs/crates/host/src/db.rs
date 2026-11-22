//! Read-only access to the host database (`workspaces` table).
//!
//! The spike never writes: it is pointed at a copy of Organon's `host.db`.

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
        let branch: String = row.get(5)?;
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
                branch: (!branch.is_empty()).then_some(branch),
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
                    branch text not null, head_sha text, upstream_owner text,
                    upstream_repo text, upstream_branch text, name text not null default '',
                    type text not null default 'worktree', created_at integer not null,
                    archived_at integer);
                 insert into workspaces values
                    ('a', 'p', '/w/a', 'main', 'abc', 'acme', 'foo', 'main', 'A', 'local', 1, null),
                    ('b', null, '/w/b', 'x', null, null, null, null, 'B', 'session', 2, null),
                    ('c', 'p', '/w/c', 'y', null, null, null, null, 'C', 'worktree', 3, 99);",
            )?;
        }
        let workspaces = live_workspaces(&open_read_only(&path)?)?;
        assert_eq!(
            workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(workspaces[1].is_session());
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
