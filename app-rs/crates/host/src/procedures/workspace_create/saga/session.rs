//! `workspaces.createSession` (workspace-creation/procedures/create-session.ts), behind
//! `ORGANON_NEXT_WORKSPACE_SESSION=1`: a project-less session workspace, a new git repository on
//! `main` in its own folder under `<app home>/sessions`, with the row, the naming job, the first
//! agents and a command terminal in the original's order. The `workspace:changed` event, the
//! naming job and the agents are the original's, asked for over the bridge, as for `create`.
//!
//! Stay the original's, handed back before the folder is made: input zod refuses or this host
//! does not check, a launch only the original validates, a command with no terminal layer here,
//! a naming agent the bridge cannot carry, and a folder the session-path guard refuses. A failed
//! claim of the folder that is not a lost race also goes there: nothing of it is left behind.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::super::super::workspace_cleanup::ops::{Deleted, remove_inside_sessions_root};
use super::super::super::workspace_update::tags_input;
use super::super::super::{Answer, Caller, Ctx, read_db};
use super::super::{
    deduplicate_branch_name, generate_friendly_branch_name, sanitize_branch_candidate,
};
use super::{
    BRIDGE_ID_MAX, Launch, NewRow, check_launches, find_workspace, insert, internal, is_uuid,
    launch_agents, layer, publish, read_launch, shape_of, start_terminal, text,
};
use crate::bridge::{Message, WorkspaceChange};
use crate::trpc::{Call, Output};
use crate::{js, node_path};

/// `NEW_SESSION_NAME`.
const NEW_SESSION_NAME: &str = "New session";

/// `createSessionInputSchema`.
struct Input {
    id: Option<String>,
    name: Option<String>,
    agents: Vec<Launch>,
    command: Option<String>,
    naming_prompt: Option<String>,
    naming_agent: Option<String>,
    tags: Vec<String>,
}

/// The input, or `Err` for the original: zod refuses it. Other keys are stripped, as zod does.
fn read_input(input: &Map<String, Value>) -> Result<Input, ()> {
    let id = text(input, "id")?;
    if id.as_deref().is_some_and(|id| !is_uuid(id)) {
        return Err(());
    }
    let agents = match input.get("agents") {
        None => Vec::new(),
        Some(Value::Array(list)) => list.iter().map(read_launch).collect::<Result<_, _>>()?,
        Some(_) => return Err(()),
    };
    let tags = match input.get("tags") {
        None => Vec::new(),
        Some(tags) => tags_input(tags).ok_or(())?,
    };
    Ok(Input {
        id,
        name: text(input, "name")?,
        agents,
        command: text(input, "command")?,
        naming_prompt: text(input, "namingPrompt")?,
        naming_agent: text(input, "namingAgent")?,
        tags,
    })
}

/// `{ workspace, terminals, agents }`, with the row's dates as superjson sends them.
fn answer(workspace: Value, terminals: Vec<Value>, agents: Vec<Value>) -> Answer {
    let mut meta = BTreeMap::new();
    meta.insert("workspace.createdAt".to_owned(), json!(["Date"]));
    meta.insert("workspace.updatedAt".to_owned(), json!(["Date"]));
    Answer::Value(Output::Value {
        json: json!({ "workspace": workspace, "terminals": terminals, "agents": agents }),
        meta,
    })
}

/// `claimedSessionNames`: the folders in the sessions root, and every session row's folder name,
/// archived ones included. `None` when the database cannot be read.
async fn claimed_session_names(ctx: &Ctx, root: &str) -> Option<Vec<String>> {
    let mut names: Vec<String> = match std::fs::read_dir(root) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return None,
    };
    let rows = read_db(ctx, |c| {
        let mut select =
            c.prepare("select \"worktree_path\" from \"workspaces\" where \"project_id\" is null")?;
        select
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
    .await?;
    names.extend(rows.iter().map(|path| basename(path)));
    Some(names)
}

/// `path.basename`: the last segment, trailing separators ignored.
fn basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or_default().to_owned()
}

/// `safeResolveSessionPath`: `<root>/<name>` when strictly inside the root.
fn safe_session_path(root: &str, name: &str) -> Option<String> {
    let path = node_path::resolve(&[root, name])?;
    path.strip_prefix(root)
        .is_some_and(|rest| rest.starts_with('/'))
        .then_some(path)
}

pub(in crate::procedures) async fn create_session(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let path = call.path.as_str();
    let Some(Ok(input)) = super::super::super::input::object(&call)
        .as_ref()
        .map(read_input)
    else {
        return Answer::Original;
    };
    let app_home = ctx.app_home().filter(|h| node_path::is_absolute(h));
    let (Some(bridge), Some(app_home), Some(_)) =
        (ctx.bridge.clone(), app_home, ctx.organization_id.as_ref())
    else {
        return Answer::Original;
    };

    // A session workspace's chats are the original's (`sessions::created`).
    if let Err(answer) = check_launches(&ctx, None, &input.agents, path).await {
        return answer;
    }
    // A retry with the same id answers the row it made.
    if let Some(id) = input.id.clone() {
        let Some(existing) = read_db(&ctx, move |c| find_workspace(c, &id)).await else {
            return Answer::Original;
        };
        if let Some(row) = existing {
            return answer(shape_of(&ctx, &row), Vec::new(), Vec::new());
        }
    }

    let composer = input
        .agents
        .first()
        .map(|l| js::trim(&l.prompt).to_owned())
        .filter(|p| !p.is_empty())
        .or_else(|| {
            input
                .naming_prompt
                .as_deref()
                .map(|p| js::trim(p).to_owned())
        })
        .unwrap_or_default();
    let want_ai = input.name.is_none() && !composer.is_empty();
    let naming_agent = input
        .agents
        .first()
        .map(|l| l.agent.clone())
        .or_else(|| input.naming_agent.clone());
    if want_ai
        && naming_agent
            .as_ref()
            .is_some_and(|a| a.chars().count() > BRIDGE_ID_MAX)
    {
        return Answer::Original;
    }
    let layer = layer(&ctx);
    if input.command.is_some() && layer.is_none() {
        return Answer::Original;
    }

    let typed = input.name.as_deref().map(js::trim).unwrap_or_default();
    let candidate = Some(sanitize_branch_candidate(typed))
        .filter(|c| !c.is_empty())
        .or_else(|| {
            let id = input.id.clone().or_else(js::random_uuid)?;
            let short: String = id.chars().take(8).collect();
            Some(format!("{}-{short}", generate_friendly_branch_name()))
        });
    let Some(candidate) = candidate else {
        return Answer::Original;
    };

    // Deduped against folders and rows; the folder's own claim settles a race, then again.
    let root = node_path::join(&[&app_home, "sessions"]);
    let mut repo = None;
    for attempt in 0..3 {
        let Some(claimed) = claimed_session_names(&ctx, &root).await else {
            return Answer::Original;
        };
        let folder = deduplicate_branch_name(&candidate, &claimed);
        let Some(session_path) = safe_session_path(&root, &folder) else {
            return Answer::Original;
        };
        let made = super::super::super::project_create::create_empty(&root, &folder, true).await;
        match made {
            Some(resolved) => {
                repo = Some(resolved.repo_path);
                break;
            }
            None if attempt < 2 && std::fs::symlink_metadata(&session_path).is_ok() => {}
            None => return Answer::Original,
        }
    }
    let Some(repo) = repo else {
        return Answer::Original;
    };

    let Some(new_id) = input.id.clone().or_else(js::random_uuid) else {
        let _ = remove_inside_sessions_root(&repo, &app_home).await;
        return Answer::Original;
    };
    let row = NewRow {
        id: new_id.clone(),
        project_id: None,
        worktree: repo.clone(),
        branch: Some("main".into()),
        name: Some(typed)
            .filter(|t| !t.is_empty())
            .unwrap_or(NEW_SESSION_NAME)
            .to_owned(),
        kind: "session",
        user: caller.user_id.clone(),
        tags: input.tags.clone(),
    };
    let row = match insert(&ctx, row).await {
        Ok(row) => row,
        Err(e) => {
            // The folder holds only the scaffold made by this call.
            if let Deleted::OutsideRoot | Deleted::Failed(_) =
                remove_inside_sessions_root(&repo, &app_home).await
            {
                eprintln!(
                    "[workspaces.createSession] failed to clean up session folder after insert failure: {repo}"
                );
            }
            if let Some(id) = input.id.clone()
                && let Some(Some(winner)) = read_db(&ctx, move |c| find_workspace(c, &id)).await
            {
                return answer(shape_of(&ctx, &winner), Vec::new(), Vec::new());
            }
            return internal(e, path);
        }
    };
    let created = Message::Workspace {
        workspace_id: new_id.clone(),
        change: WorkspaceChange::Created,
    };
    publish(&bridge, created, "workspace:changed").await;

    if want_ai {
        let naming = Message::StartNaming {
            workspace_id: new_id.clone(),
            prompt: composer,
            branch: None,
            agent: naming_agent,
        };
        publish(&bridge, naming, "naming").await;
    }

    let launches: Vec<Value> = input.agents.iter().map(|l| l.raw.clone()).collect();
    // A session workspace has no project: its chats are the original's.
    let agents = launch_agents(&ctx, None, &bridge, &new_id, &launches);
    let command = async {
        let (Some(command), Some(layer)) = (&input.command, &layer) else {
            return None;
        };
        match start_terminal(layer, &new_id, command.clone(), None).await {
            Ok(terminal) => Some(terminal),
            Err(e) => {
                eprintln!(
                    "[workspaces.createSession] command warning: Failed to start command terminal: {e}"
                );
                None
            }
        }
    };
    let (agents, command) = tokio::join!(agents, command);
    let terminals: Vec<Value> = command
        .map(|terminal| json!({ "terminalId": terminal, "label": "Command" }))
        .into_iter()
        .collect();

    let id = new_id.clone();
    let latest = read_db(&ctx, move |c| find_workspace(c, &id))
        .await
        .flatten()
        .unwrap_or(row);
    answer(shape_of(&ctx, &latest), terminals, agents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_paths_stay_inside_the_root() {
        assert_eq!(
            safe_session_path("/a/sessions", "cheerful-umbrella-1a2b3c4d").as_deref(),
            Some("/a/sessions/cheerful-umbrella-1a2b3c4d")
        );
        for name in ["", ".", "..", "../x", "/etc"] {
            assert_eq!(safe_session_path("/a/sessions", name), None, "{name}");
        }
        assert_eq!(basename("/a/sessions/x/"), "x");
        assert_eq!(basename("/a/sessions/y"), "y");
    }
}
