//! `workspace.get`, `workspace.repositories` and `workspace.list` (trpc/router/workspace).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};

use super::{Answer, Caller, Ctx, read_db};
use crate::js;
use crate::trpc::{Call, Output};

/// The `workspaces` columns in schema order, as drizzle returns a row: (column, key).
const COLUMNS: [(&str, &str); 19] = [
    ("id", "id"),
    ("project_id", "projectId"),
    ("worktree_path", "worktreePath"),
    ("branch", "branch"),
    ("head_sha", "headSha"),
    ("upstream_owner", "upstreamOwner"),
    ("upstream_repo", "upstreamRepo"),
    ("upstream_branch", "upstreamBranch"),
    ("pull_request_id", "pullRequestId"),
    ("suppressed_pull_request_id", "suppressedPullRequestId"),
    ("name", "name"),
    ("type", "type"),
    ("task_id", "taskId"),
    ("created_by_user_id", "createdByUserId"),
    ("created_at", "createdAt"),
    ("updated_at", "updatedAt"),
    ("last_activity_at", "lastActivityAt"),
    ("archived_at", "archivedAt"),
    ("archive_reason", "archiveReason"),
];

fn select_columns() -> String {
    COLUMNS
        .iter()
        .map(|(column, _)| format!("\"{column}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A SQLite value as drizzle hands it to JSON: an integral REAL is a plain number in JS.
pub(super) fn json_value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 => {
            json!(f as i64)
        }
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(String::from_utf8_lossy(b)),
    }
}

type Row = Map<String, Value>;

fn read_rows(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
) -> rusqlite::Result<Vec<Row>> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map(params, |row| {
        let mut map = Row::new();
        for (index, (_, key)) in COLUMNS.iter().enumerate() {
            map.insert((*key).to_owned(), json_value(row.get_ref(index)?));
        }
        Ok(map)
    })?;
    rows.collect()
}

pub(super) fn find_workspace(conn: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    let sql = format!(
        "select {} from \"workspaces\" where \"workspaces\".\"id\" = ?1 limit 1",
        select_columns()
    );
    Ok(read_rows(conn, &sql, &[&id])?.into_iter().next())
}

pub(super) fn input_string(call: &Call, key: &str) -> Option<String> {
    super::input::plain(call)
        .ok()??
        .get(key)?
        .as_str()
        .map(str::to_owned)
}

pub(super) fn text<'a>(row: &'a Row, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = input_string(&call, "id") else {
        return Answer::Original;
    };
    let Some(found) = read_db(&ctx, move |conn| find_workspace(conn, &id)).await else {
        return Answer::Original;
    };
    let Some(mut row) = found else {
        return Answer::not_found("Workspace not found", &call.path);
    };
    let Some(path) = text(&row, "worktreePath").map(Path::new) else {
        return Answer::Original;
    };
    let Some(missing) = js::is_missing_path(path) else {
        return Answer::Original;
    };
    let repository_missing = if missing {
        false
    } else {
        match js::is_worktree_repository_missing(path) {
            Some(value) => value,
            None => return Answer::Original,
        }
    };
    row.insert("worktreeExists".into(), json!(!missing));
    row.insert("repositoryMissing".into(), json!(repository_missing));
    Answer::Value(Output::json(Value::Object(row)))
}

pub async fn repositories(ctx: Ctx, call: Call) -> Answer {
    let Some(id) = input_string(&call, "workspaceId") else {
        return Answer::Original;
    };
    let read = read_db(&ctx, move |conn| {
        let Some(row) = find_workspace(conn, &id)? else {
            return Ok(None);
        };
        let repo_path: Option<String> = match text(&row, "projectId") {
            Some(project) => conn
                .query_row(
                    "select \"repo_path\" from \"projects\" where \"projects\".\"id\" = ?1 limit 1",
                    [project],
                    |r| r.get(0),
                )
                .map(Some)
                .or_else(|e| {
                    if e == rusqlite::Error::QueryReturnedNoRows {
                        Ok(None)
                    } else {
                        Err(e)
                    }
                })?,
            None => None,
        };
        Ok(Some((row, repo_path)))
    })
    .await;
    let Some(found) = read else {
        return Answer::Original;
    };
    let Some((row, repo_path)) = found else {
        return Answer::not_found("Workspace not found", &call.path);
    };
    let name = js::basename(
        repo_path
            .as_deref()
            .or(text(&row, "worktreePath"))
            .unwrap_or_default(),
    );
    Answer::Value(Output::json(json!([{
        "id": row.get("id"),
        "path": ".",
        "name": name,
        "primary": true,
    }])))
}

/// JavaScript's default sort: by UTF-16 code units.
fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub async fn list(ctx: Ctx, call: Call, caller: Caller) -> Answer {
    let Ok(input) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let include_archived = match &input {
        None => false,
        Some(Value::Object(input)) => match input.get("includeArchived") {
            None => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Answer::Original,
        },
        Some(_) => return Answer::Original,
    };
    let viewer = caller.user_id.clone();
    let read = read_db(&ctx, move |conn| {
        let deleted: HashSet<String> = conn
            .prepare("select \"id\" from \"projects\" where \"projects\".\"deleted_at\" is not null")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let rows = if include_archived {
            read_rows(conn, &format!("select {} from \"workspaces\"", select_columns()), &[])?
                .into_iter()
                .filter(|row| text(row, "projectId").is_none_or(|p| !deleted.contains(p)))
                .collect()
        } else {
            read_rows(
                conn,
                &format!("select {} from \"workspaces\" where \"workspaces\".\"archived_at\" is null", select_columns()),
                &[],
            )?
        };
        let project_names: HashMap<String, String> = conn
            .prepare("select \"id\", \"name\", \"repo_path\" from \"projects\"")?
            .query_map([], |r| {
                let (id, name, repo): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
                Ok((id, if name.is_empty() { js::basename(&repo) } else { name }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut tags: HashMap<String, Vec<String>> = HashMap::new();
        if !rows.is_empty() {
            let ids: Vec<&str> = rows.iter().filter_map(|r| text(r, "id")).collect();
            let placeholders = vec!["?"; ids.len()].join(", ");
            let sql = format!(
                "select \"workspace_id\", \"tag\", \"created_by_user_id\" from \"workspace_tags\" where \"workspace_tags\".\"workspace_id\" in ({placeholders})"
            );
            let mut statement = conn.prepare(&sql)?;
            let assignments = statement.query_map(rusqlite::params_from_iter(ids), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            for assignment in assignments {
                let (workspace, tag, creator) = assignment?;
                let creator = (!creator.is_empty()).then_some(creator);
                let visible = creator.is_none() || viewer.is_none() || creator == viewer;
                if visible {
                    tags.entry(workspace).or_default().push(tag);
                }
            }
            for list in tags.values_mut() {
                list.sort_by(|a, b| utf16_cmp(a, b));
            }
        }
        // `stat` each live worktree here, off the async threads: a slow volume must not stall them.
        let exists: Vec<Option<bool>> = rows
            .iter()
            .map(|row| {
                if row.get("archivedAt").is_some_and(|v| !v.is_null()) {
                    return Some(false);
                }
                js::is_missing_path(Path::new(text(row, "worktreePath")?)).map(|missing| !missing)
            })
            .collect();
        Ok((rows, project_names, tags, exists))
    })
    .await;
    let Some((rows, project_names, mut tags, exists)) = read else {
        return Answer::Original;
    };

    let organization_id = ctx.organization_id.clone().unwrap_or_default();
    let host_id = ctx.host_id().to_owned();
    let mut out = Vec::with_capacity(rows.len());
    let mut meta = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let int = |key: &str| row.get(key).and_then(Value::as_i64);
        let created_at = int("createdAt").unwrap_or(0);
        let updated_at = int("updatedAt").filter(|v| *v != 0).unwrap_or(created_at);
        let Some(worktree_exists) = exists[index] else {
            return Answer::Original;
        };
        let name = text(row, "name")
            .filter(|n| !n.is_empty())
            .or(text(row, "branch"))
            .unwrap_or_default();
        let id = text(row, "id").unwrap_or_default().to_owned();
        out.push(json!({
            "id": id,
            "organizationId": organization_id,
            "projectId": row.get("projectId"),
            "hostId": host_id,
            "name": name,
            "branch": row.get("branch"),
            "type": row.get("type"),
            "createdByUserId": row.get("createdByUserId"),
            "taskId": row.get("taskId"),
            "createdAt": js::iso_string(created_at),
            "updatedAt": js::iso_string(updated_at),
            "tags": tags.remove(&id).unwrap_or_default(),
            "worktreePath": row.get("worktreePath"),
            "worktreeExists": worktree_exists,
            "projectName": text(row, "projectId").map(|p| project_names.get(p).cloned()),
            "lastActivityAt": row.get("lastActivityAt"),
            "archivedAt": row.get("archivedAt"),
            "archiveReason": row.get("archiveReason"),
        }));
        meta.insert(format!("{index}.createdAt"), json!(["Date"]));
        meta.insert(format!("{index}.updatedAt"), json!(["Date"]));
    }
    Answer::Value(Output::Value {
        json: Value::Array(out),
        meta,
    })
}
