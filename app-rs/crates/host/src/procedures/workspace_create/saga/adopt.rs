//! `workspaceCreation.adopt` (workspace-creation/procedures/adopt.ts and
//! shared/adopt-existing-worktree.ts): a worktree already on disk gets a workspace row. The v1
//! migration is its one caller.

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::super::super::issue_search::Unresolved;
use super::super::super::terminals::{error, internal};
use super::super::super::workspace::find_workspace;
use super::super::super::{Answer, Caller, Ctx, read_db, write_db};
use super::{BTreeMap, worktree};
use super::{NewRow, git_env, insert, is_dir, normalize, publish, read_project, to_cloud_shape};
use crate::bridge::{Bridge, Message, WorkspaceChange};
use crate::git_env::Env;
use crate::js;
use crate::trpc::{Call, Output};

const INDEPENDENT: &str = "This branch uses the project's shared checkout. Create a Local workspace or choose another branch for a worktree.";

pub(in crate::procedures) async fn adopt(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.as_str();
    let Some(input) = super::super::super::input::object(&call) else {
        return Answer::Refused;
    };
    let text = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_owned);
    let optional = |key: &str| match input.get(key) {
        None => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    };
    let (Some(project_id), Some(name), Some(branch)) =
        (text("projectId"), text("workspaceName"), text("branch"))
    else {
        return Answer::Refused;
    };
    let (Some(base), Some(relink), Some(at)) = (
        optional("baseBranch"),
        optional("existingWorkspaceId"),
        optional("worktreePath"),
    ) else {
        return Answer::Refused;
    };
    // shortcut: no caller relinks to a known id, so `existingWorkspaceId` is refused; port that
    // branch of adoptExistingWorktree when one does.
    let Some(bridge) = ctx.bridge.clone().filter(|_| relink.is_none()) else {
        return Answer::Refused;
    };
    let id = project_id.clone();
    let Some(project) = read_db(&ctx, move |c| read_project(c, &id)).await else {
        return Answer::Refused;
    };
    let Some(project) = project else {
        return Unresolved::NotSetup(project_id).answer(path);
    };
    // A missing folder's error has a `cause` this host does not word.
    if !is_dir(&project.repo) {
        return Answer::Refused;
    }
    let repo = project.repo;
    let mut branch = js::trim(&branch).to_owned();
    if branch.is_empty() {
        return error("BAD_REQUEST", "Branch name is empty", path);
    }
    let env = git_env(&ctx, &repo).await;
    let worktree_path = match at {
        Some(at) => {
            let Some(actual) = worktree::branch_at_path(&env, &repo, &at).await else {
                let message = format!("No git worktree registered at \"{at}\"");
                return error("NOT_FOUND", &message, path);
            };
            branch = actual;
            at
        }
        None => match worktree::worktree_of_branch(&env, &repo, &branch).await {
            Some(found) => found,
            None => {
                let message = format!("No existing worktree for branch \"{branch}\"");
                return error("NOT_FOUND", &message, path);
            }
        },
    };
    if normalize(&repo) == normalize(&worktree_path) {
        return error("CONFLICT", INDEPENDENT, path);
    }
    let adopted = Adopted {
        ctx: &ctx,
        bridge: &bridge,
        env: &env,
        repo: &repo,
        project_id: &project.id,
        branch: &branch,
        worktree: &worktree_path,
        base: base.as_deref().filter(|b| !b.is_empty()),
    };
    let row = match adopted.row(name, caller.user_id).await {
        Ok(row) => row,
        Err(answer) => return answer,
    };
    let mut meta = BTreeMap::new();
    meta.insert("workspace.createdAt".to_owned(), json!(["Date"]));
    meta.insert("workspace.updatedAt".to_owned(), json!(["Date"]));
    Answer::Value(Output::Value {
        json: json!({ "workspace": to_cloud_shape(&ctx, &row), "terminals": [], "warnings": [] }),
        meta,
    })
}

struct Adopted<'a> {
    ctx: &'a Ctx,
    bridge: &'a Bridge,
    env: &'a Env,
    repo: &'a str,
    project_id: &'a str,
    branch: &'a str,
    worktree: &'a str,
    base: Option<&'a str>,
}

impl Adopted<'_> {
    /// `adoptExistingWorktree` without a relink: the row on this branch and path, the row on
    /// this path re-pointed at the branch, or a new row.
    async fn row(&self, name: String, user: Option<String>) -> Result<Map<String, Value>, Answer> {
        let refused = || Answer::Refused;
        let on_branch = self.live("branch", self.branch).await.ok_or_else(refused)?;
        if let Some(row) = on_branch
            .filter(|r| r.get("worktreePath").and_then(Value::as_str) == Some(self.worktree))
        {
            self.record_base().await;
            return Ok(row);
        }
        if let Some(row) = self
            .live("worktree_path", self.worktree)
            .await
            .ok_or_else(refused)?
        {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            self.delete_conflicts(&id).await.ok_or_else(refused)?;
            let updated = self.rename_branch(id.clone()).await.ok_or_else(refused)?;
            let messages = [
                Message::BranchChosen {
                    workspace_id: id.clone(),
                },
                Message::Workspace {
                    workspace_id: id,
                    change: WorkspaceChange::Updated,
                },
            ];
            if let Err(e) = self.bridge.publish(&messages).await {
                eprintln!("[workspaceCreation.adopt] workspace:changed was not sent: {e:#}");
            }
            self.record_base().await;
            if let Some(row) = updated {
                return Ok(row);
            }
        }
        let id = js::random_uuid().ok_or_else(refused)?;
        self.record_base().await;
        self.delete_conflicts(&id).await.ok_or_else(refused)?;
        let new = NewRow {
            id: id.clone(),
            project_id: Some(self.project_id.to_owned()),
            worktree: self.worktree.to_owned(),
            branch: Some(self.branch.to_owned()),
            name,
            kind: "worktree",
            user,
            tags: Vec::new(),
        };
        let row = insert(self.ctx, new).await.map_err(|e| {
            let message = format!("Failed to persist workspace locally: {e}");
            internal(message, "workspaceCreation.adopt")
        })?;
        let created = Message::Workspace {
            workspace_id: id,
            change: WorkspaceChange::Created,
        };
        publish(self.bridge, created, "workspace:changed").await;
        Ok(row)
    }

    /// The live worktree row of this project whose `column` is `value`.
    async fn live(&self, column: &'static str, value: &str) -> Option<Option<Map<String, Value>>> {
        let (project, value) = (self.project_id.to_owned(), value.to_owned());
        read_db(self.ctx, move |c| {
            let sql = format!(
                "select id from workspaces where project_id = ?1 and type = 'worktree'
                   and {column} = ?2 and archived_at is null limit 1"
            );
            let id: Option<String> = c
                .query_row(&sql, [&project, &value], |r| r.get(0))
                .optional()?;
            match id {
                Some(id) => find_workspace(c, &id),
                None => Ok(None),
            }
        })
        .await
    }

    /// `updateLocalWorkspace(ctx, id, { branch })`, read back; `Some(None)` when the row is gone.
    async fn rename_branch(&self, id: String) -> Option<Option<Map<String, Value>>> {
        let (branch, now) = (
            self.branch.to_owned(),
            super::super::super::agent_configs::now_ms(),
        );
        write_db(self.ctx, move |tx| {
            tx.execute(
                "update workspaces set branch = ?1, updated_at = ?2 where id = ?3",
                params![branch, now, id],
            )?;
            find_workspace(tx, &id)
        })
        .await
    }

    /// `deleteLocalWorkspaceConflicts`: other live rows claiming this branch or path go, unless
    /// they are the project's own checkout.
    async fn delete_conflicts(&self, keep: &str) -> Option<()> {
        let (project, branch, path, keep) = (
            self.project_id.to_owned(),
            self.branch.to_owned(),
            self.worktree.to_owned(),
            keep.to_owned(),
        );
        let repo = normalize(self.repo);
        let deleted = write_db(self.ctx, move |tx| {
            let rows: Vec<(String, String)> = tx
                .prepare(
                    "select id, worktree_path from workspaces where project_id = ?1
                       and type = 'worktree' and (branch = ?2 or worktree_path = ?3)
                       and id != ?4 and archived_at is null",
                )?
                .query_map(params![project, branch, path, keep], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut deleted = Vec::new();
            for (id, worktree) in rows {
                if normalize(&worktree) != repo {
                    tx.execute("delete from workspaces where id = ?1", [&id])?;
                    deleted.push(id);
                }
            }
            Ok(deleted)
        })
        .await?;
        for id in deleted {
            let message = Message::Workspace {
                workspace_id: id,
                change: WorkspaceChange::Deleted,
            };
            publish(self.bridge, message, "workspace:changed").await;
        }
        Some(())
    }

    async fn record_base(&self) {
        if let Some(base) = self.base {
            worktree::record_base_branch(self.env, self.repo, self.branch, base).await;
        }
    }
}
