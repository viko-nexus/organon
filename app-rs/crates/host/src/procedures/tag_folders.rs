//! `tagFolders.list` (trpc/router/tag-folders, tag-folders/tag-folder-store.ts).

use serde_json::{Value, json};

use super::workspace::json_value;
use super::{Answer, Caller, Ctx, read_db};
use crate::js;
use crate::trpc::Output;

pub(super) struct Folder {
    pub(super) scope: String,
    pub(super) tag: String,
    creator: Option<String>,
    pub(super) display_name: Value,
    pub(super) color: Value,
    pub(super) tab_order: Value,
}

fn read_all(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<Folder>> {
    conn.prepare(
        "select \"scope\", \"tag\", \"created_by_user_id\", \"display_name\", \"color\", \"tab_order\" from \"tag_folder_settings\"",
    )?
    .query_map([], |r| {
        let creator: String = r.get(2)?;
        Ok(Folder {
            scope: r.get(0)?,
            tag: r.get(1)?,
            creator: (!creator.is_empty()).then_some(creator),
            display_name: json_value(r.get_ref(3)?),
            color: json_value(r.get_ref(4)?),
            tab_order: json_value(r.get_ref(5)?),
        })
    })?
    .collect()
}

/// `getAllTagFolderSettings`: what `viewer` sees, by scope then tag.
pub(super) fn all_visible(
    conn: &rusqlite::Connection,
    viewer: Option<&str>,
) -> rusqlite::Result<Vec<Folder>> {
    Ok(visible(read_all(conn)?, viewer))
}

pub async fn list(ctx: Ctx, caller: Caller) -> Answer {
    let viewer = caller.user_id.clone();
    let Some(chosen) = read_db(&ctx, move |conn| all_visible(conn, viewer.as_deref())).await else {
        return Answer::Original;
    };
    let out: Vec<Value> = chosen
        .into_iter()
        .map(|f| {
            json!({
                "scope": f.scope,
                "tag": f.tag,
                "displayName": f.display_name,
                "color": f.color,
                "tabOrder": f.tab_order,
            })
        })
        .collect();
    Answer::Value(Output::json(Value::Array(out)))
}

fn visible(rows: Vec<Folder>, viewer: Option<&str>) -> Vec<Folder> {
    // visibleRows: one row per (scope, tag), the viewer's own winning over a creator-less one,
    // in first-seen order like a JavaScript Map.
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut chosen: Vec<Folder> = Vec::new();
    for row in rows {
        let creator = row.creator.as_deref();
        if !(creator.is_none() || viewer.is_none() || creator == viewer) {
            continue;
        }
        let key = (row.scope.clone(), row.tag.clone());
        let own = creator.is_some() && creator == viewer;
        match keys.iter().position(|k| *k == key) {
            None => {
                keys.push(key);
                chosen.push(row);
            }
            Some(at) if own => chosen[at] = row,
            Some(_) => {}
        }
    }
    chosen.sort_by(|a, b| {
        js::locale_compare(&a.scope, &b.scope).then_with(|| js::locale_compare(&a.tag, &b.tag))
    });
    chosen
}
