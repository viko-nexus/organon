//! `workspace.update` (trpc/router/workspace, wave 4-2): a workspace's name, branch and tags,
//! as `updateLocalWorkspace` writes them, then `workspace:changed` through the bridge. A name or
//! branch first cancels the naming job and waits for a rename it is committing
//! (`cancelAndWaitWorkspaceTitleCommit`); naming then stops for a typed name and keeps the chosen
//! branch. A `taskId` goes to the original: linking a task calls the cloud.

use std::collections::BTreeMap;

use rusqlite::params;
use serde_json::{Map, Value, json};

use super::workspace::{find_workspace, text};
use super::{Answer, Caller, Ctx, read_db, write_db};
use crate::bridge::{Message, WorkspaceChange};
use crate::js;
use crate::trpc::{Call, Output};

/// `WORKSPACE_TAGS_MAX_PER_WORKSPACE`.
const MAX_TAGS: usize = 32;

struct Patch {
    name: Option<String>,
    branch: Option<String>,
    /// `workspaceTagsInputSchema`: normalized, deduplicated, sorted.
    tags: Option<Vec<String>>,
}

/// The input, or `None` for the original: a refused field, or a `taskId`.
fn patch_input(input: &Map<String, Value>) -> Option<(String, Patch)> {
    let id = input.get("id")?.as_str()?;
    if !super::config::is_uuid(id) || input.contains_key("taskId") {
        return None;
    }
    let text_field = |key: &str| -> Option<Option<String>> {
        match input.get(key) {
            None => Some(None),
            Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
            Some(_) => None,
        }
    };
    let tags = match input.get("tags") {
        None => None,
        Some(tags) => Some(tags_input(tags)?),
    };
    Some((
        id.to_owned(),
        Patch {
            name: text_field("name")?,
            branch: text_field("branch")?,
            tags,
        },
    ))
}

/// `workspaceTagsInputSchema`: normalized, deduplicated, sorted, at most 32.
pub(super) fn tags_input(value: &Value) -> Option<Vec<String>> {
    let mut tags = value
        .as_array()?
        .iter()
        .map(super::tag_folders::tag_input)
        .collect::<Option<Vec<_>>>()?;
    // `[...new Set(tags)].sort()`: ASCII tags sort by byte as by UTF-16 unit.
    tags.sort();
    tags.dedup();
    (tags.len() <= MAX_TAGS).then_some(tags)
}

/// `getWorkspaceTags`: what `viewer` sees, normalized and sorted.
fn visible_tags(
    conn: &rusqlite::Connection,
    id: &str,
    viewer: Option<&str>,
) -> rusqlite::Result<Option<Vec<String>>> {
    let mut select = conn.prepare(
        "select \"tag\", \"created_by_user_id\" from \"workspace_tags\" where \"workspace_tags\".\"workspace_id\" = ?1",
    )?;
    let rows: Vec<(String, String)> = select
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut tags = Vec::new();
    for (tag, creator) in rows {
        if !(creator.is_empty() || viewer.is_none_or(|v| v == creator)) {
            continue;
        }
        // `normalizeWorkspaceTag`; JavaScript's lower case is not reproduced outside ASCII.
        if !tag.is_ascii() {
            return Ok(None);
        }
        let tag = js::trim(&tag).to_ascii_lowercase();
        if !tag.is_empty() && tag.len() <= 64 {
            tags.push(tag);
        }
    }
    tags.sort();
    tags.dedup();
    Ok(Some(tags))
}

/// `toCloudShape(row)` with the viewer's tags, as the procedure answers.
fn cloud_shape(ctx: &Ctx, row: &Map<String, Value>, tags: Vec<String>) -> Answer {
    let mut json = to_cloud_shape(ctx, row);
    json["tags"] = json!(tags);
    let mut meta = BTreeMap::new();
    meta.insert("createdAt".to_owned(), json!(["Date"]));
    meta.insert("updatedAt".to_owned(), json!(["Date"]));
    Answer::Value(Output::Value { json, meta })
}

/// `toCloudShape(row)`: its two dates are ISO strings, which superjson marks as `Date`.
pub(super) fn to_cloud_shape(ctx: &Ctx, row: &Map<String, Value>) -> Value {
    let int = |key: &str| row.get(key).and_then(Value::as_i64);
    let created_at = int("createdAt").unwrap_or(0);
    let updated_at = int("updatedAt").filter(|v| *v != 0).unwrap_or(created_at);
    let name = text(row, "name")
        .filter(|n| !n.is_empty())
        .or(text(row, "branch"))
        .unwrap_or_default();
    json!({
            "id": row.get("id"),
            "organizationId": ctx.organization_id.clone().unwrap_or_default(),
            "projectId": row.get("projectId"),
            "hostId": ctx.host_id(),
            "name": name,
            "branch": row.get("branch"),
            "type": row.get("type"),
            "createdByUserId": row.get("createdByUserId"),
            "taskId": row.get("taskId"),
            "createdAt": js::iso_string(created_at),
        "updatedAt": js::iso_string(updated_at),
    })
}

pub async fn update(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    if ctx.organization_id.is_none() {
        return Answer::Original;
    }
    let Some(bridge) = ctx.bridge.clone() else {
        return Answer::Original;
    };
    let Some((id, patch)) = super::input::object(&call).as_ref().and_then(patch_input) else {
        return Answer::Original;
    };
    let viewer = caller.user_id.clone();
    let (read_id, read_viewer) = (id.clone(), viewer.clone());
    let current = read_db(&ctx, move |conn| {
        let row = find_workspace(conn, &read_id)?;
        let tags = visible_tags(conn, &read_id, read_viewer.as_deref())?;
        Ok(row.zip(tags))
    })
    .await;
    let Some(Some((current, tags))) = current else {
        // Not there: the original's NOT_FOUND.
        return Answer::Original;
    };
    if patch.name.is_none() && patch.branch.is_none() && patch.tags.is_none() {
        return cloud_shape(&ctx, &current, tags);
    }
    // The naming job is cancelled (waiting for a rename it is committing) and told what the user
    // chose before the write, in one bridge call: had it failed, nothing is written and the
    // original takes the call; once it is done, the original's own run would reach the same end.
    let chosen = if patch.name.is_some() {
        Some(Message::NameChosen {
            workspace_id: id.clone(),
        })
    } else {
        patch.branch.as_ref().map(|_| Message::BranchChosen {
            workspace_id: id.clone(),
        })
    };
    if let Some(chosen) = chosen {
        let cancel = Message::CancelNaming {
            workspace_id: id.clone(),
        };
        if let Err(error) = bridge
            .publish_once(&[cancel, chosen], crate::bridge::CANCEL_NAMING_TIMEOUT)
            .await
        {
            eprintln!(
                "[front-door] naming for {id} was not settled, so the original takes the call: {error:#}"
            );
            return Answer::Original;
        }
    }
    let now = super::agent_configs::now_ms();
    let (write_id, write_viewer) = (id.clone(), viewer.clone());
    let written = write_db(&ctx, move |tx| {
        let mut sets = vec!["\"updated_at\" = ?1".to_owned()];
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(now)];
        for (column, value) in [("name", &patch.name), ("branch", &patch.branch)] {
            if let Some(value) = value {
                values.push(Box::new(value.clone()));
                sets.push(format!("\"{column}\" = ?{}", values.len()));
            }
        }
        values.push(Box::new(write_id.clone()));
        let sql = format!(
            "update \"workspaces\" set {} where \"workspaces\".\"id\" = ?{}",
            sets.join(", "),
            values.len()
        );
        tx.execute(&sql, rusqlite::params_from_iter(values.iter().map(|v| v.as_ref())))?;
        if let Some(tags) = &patch.tags {
            // The caller's own tags and the creator-less ones are what they read back.
            match &write_viewer {
                None => tx.execute(
                    "delete from \"workspace_tags\" where \"workspace_tags\".\"workspace_id\" = ?1",
                    [&write_id],
                )?,
                Some(user) => tx.execute(
                    "delete from \"workspace_tags\" where (\"workspace_tags\".\"workspace_id\" = ?1 and \"workspace_tags\".\"created_by_user_id\" in (?2, ''))",
                    params![write_id, user],
                )?,
            };
            let creator = write_viewer.clone().unwrap_or_default();
            for tag in tags {
                tx.execute(
                    "insert into \"workspace_tags\" (\"workspace_id\", \"tag\", \"created_by_user_id\", \"created_at\") values (?1, ?2, ?3, ?4)",
                    params![write_id, tag, creator, now],
                )?;
            }
        }
        let row = find_workspace(tx, &write_id)?;
        let tags = visible_tags(tx, &write_id, write_viewer.as_deref())?;
        Ok(row.zip(tags))
    })
    .await;
    let Some(Some((updated, tags))) = written else {
        return Answer::Original;
    };
    let message = Message::Workspace {
        workspace_id: id.clone(),
        change: WorkspaceChange::Updated,
    };
    if let Err(error) = bridge.publish(&[message]).await {
        eprintln!(
            "[front-door] workspace {id}'s update was not reported to the original: {error:#}"
        );
    }
    cloud_shape(&ctx, &updated, tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Read = (String, Option<String>, Option<String>, Option<Vec<String>>);

    fn read(input: Value) -> Option<Read> {
        patch_input(input.as_object()?).map(|(id, p)| (id, p.name, p.branch, p.tags))
    }

    #[test]
    fn the_input_is_read_as_its_schema_reads_it() {
        let id = "11111111-1111-4111-8111-111111111111";
        assert_eq!(
            read(json!({ "id": id, "name": "New", "tags": [" B", "a", "b"] })),
            Some((
                id.into(),
                Some("New".into()),
                None,
                Some(vec!["a".into(), "b".into()])
            ))
        );
        assert_eq!(
            read(json!({ "id": id })),
            Some((id.into(), None, None, None))
        );
        // Linking a task calls the cloud: the original's.
        assert_eq!(read(json!({ "id": id, "taskId": null })), None);
        assert_eq!(read(json!({ "id": id, "name": "" })), None);
        assert_eq!(read(json!({ "id": id, "branch": 5 })), None);
        assert_eq!(read(json!({ "id": id, "tags": ["é"] })), None);
        assert_eq!(read(json!({ "id": "x" })), None);
        let many: Vec<String> = (0..33).map(|n| format!("t{n}")).collect();
        assert_eq!(read(json!({ "id": id, "tags": many })), None);
        let repeated: Vec<String> = (0..40).map(|n| format!("t{}", n % 32)).collect();
        assert_eq!(
            read(json!({ "id": id, "tags": repeated })).map(|r| r.3.map(|t| t.len())),
            Some(Some(32))
        );
    }
}
