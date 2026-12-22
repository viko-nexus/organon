//! The rows `project:changed`, `workspace:changed` and `tag-folders:changed` carry, read as the
//! original's bridge reads them after a write this host made, for the `/events` clients this
//! host tells itself (6-4e-5c).

use rusqlite::Connection;
use serde_json::{Value, json};

use super::project::{field, or_number};

/// `toProjectSnapshot(getLocalProject(id))` without tag settings; `None` for no live project.
pub(crate) fn project(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    Ok(super::project_settings::live_row(conn, id)?
        .map(|row| super::project_settings::snapshot(&row)))
}

/// `getLocalWorkspace(id)` as `toWorkspaceSnapshot` gives it, and whether the row is archived.
/// An error for a tag outside ASCII, whose JavaScript lower case is not reproduced here.
pub(crate) fn workspace(conn: &Connection, id: &str) -> rusqlite::Result<Option<(Value, bool)>> {
    let Some(row) = super::workspace::find_workspace(conn, id)? else {
        return Ok(None);
    };
    let assignments: Vec<(String, String)> = conn
        .prepare(
            "select \"tag\", \"created_by_user_id\" from \"workspace_tags\" where \"workspace_tags\".\"workspace_id\" = ?1",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if assignments.iter().any(|(tag, _)| !tag.is_ascii()) {
        // Any error leaves the batch to the original.
        return Err(rusqlite::Error::InvalidQuery);
    }
    // `normalizeWorkspaceTags`: trimmed, lower case, 1 to 64 long, unique, sorted.
    let mut tags: Vec<String> = assignments
        .iter()
        .map(|(tag, _)| crate::js::trim(tag).to_ascii_lowercase())
        .filter(|tag| (1..=64).contains(&tag.len()))
        .collect();
    tags.sort();
    tags.dedup();
    let text = |key: &str| row.get(key).and_then(Value::as_str);
    let name = text("name")
        .filter(|n| !n.is_empty())
        .or(text("branch"))
        .unwrap_or_default();
    let archived = row.get("archivedAt").is_some_and(|v| !v.is_null());
    let snapshot = json!({
        "id": field(&row, "id"),
        "projectId": field(&row, "projectId"),
        "name": name,
        "branch": field(&row, "branch"),
        "type": field(&row, "type"),
        "worktreePath": field(&row, "worktreePath"),
        "taskId": field(&row, "taskId"),
        "createdByUserId": field(&row, "createdByUserId"),
        "createdAt": field(&row, "createdAt"),
        "updatedAt": or_number(&field(&row, "updatedAt"), &field(&row, "createdAt")),
        "lastActivityAt": field(&row, "lastActivityAt"),
        "tags": tags,
        "tagAssignments": assignments
            .into_iter()
            .map(|(tag, creator)| json!({
                "tag": tag,
                "createdByUserId": (!creator.is_empty()).then_some(creator),
            }))
            .collect::<Vec<_>>(),
    });
    Ok(Some((snapshot, archived)))
}

/// `broadcastTagFolderScope`'s settings: the scope as `viewer` sees it, each with its scope.
pub(crate) fn tag_folders(
    conn: &Connection,
    scope: &str,
    viewer: Option<&str>,
) -> rusqlite::Result<Value> {
    let mut settings = super::tag_folders::scope_settings(conn, scope, viewer)?;
    for setting in settings.as_array_mut().into_iter().flatten() {
        setting["scope"] = json!(scope);
    }
    Ok(settings)
}
