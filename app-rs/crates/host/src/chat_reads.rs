//! Plain-JSON read queries for the chat router. Unsupported inputs stay with tRPC.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::chat_db::{self, Cursor, PageResult, SubagentTree};

pub type LiveSessions = HashMap<String, Option<String>>;

pub enum Query {
    List(ListInput),
    Session(String),
    /// `getQueue`, for Rust chats, or any with Node chatless: Node's queue is in its memory.
    Queue(String),
    Items(PageInput),
    Outline(HistoryInput),
    Bodies(BodiesInput),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListInput {
    #[serde(default, deserialize_with = "present")]
    workspace_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    query: Option<String>,
    #[serde(default = "list_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryInput {
    session_id: String,
    #[serde(default)]
    nested_subagents: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInput {
    #[serde(flatten)]
    history: HistoryInput,
    #[serde(default, deserialize_with = "present")]
    before: Option<Cursor>,
    #[serde(default = "page_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BodiesInput {
    #[serde(flatten)]
    history: HistoryInput,
    item_ids: Vec<String>,
}

fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

fn list_limit() -> usize {
    50
}

fn page_limit() -> usize {
    200
}

impl Query {
    /// With `node_chatless` (7-r4) Node runs no chat, so every chat is read here.
    pub fn parse(path: &str, input: Value, node_chatless: bool) -> Option<Self> {
        match path {
            "listSessions" => {
                let input: ListInput = serde_json::from_value(input).ok()?;
                ((1..=200).contains(&input.limit)
                    && input.workspace_id.as_ref().is_none_or(|id| !id.is_empty())
                    && input
                        .query
                        .as_ref()
                        .is_none_or(|q| q.encode_utf16().count() <= 200))
                .then_some(Self::List(input))
            }
            "getSession" => {
                let id = input.get("sessionId")?.as_str()?.to_owned();
                (!id.is_empty()).then_some(Self::Session(id))
            }
            "getQueue" => {
                let id = input.get("sessionId")?.as_str()?.to_owned();
                (node_chatless || crate::chat_journal::rust_owned(&id)).then_some(Self::Queue(id))
            }
            "getItems" => {
                let input: PageInput = serde_json::from_value(input).ok()?;
                (!input.history.session_id.is_empty()
                    && (1..=500).contains(&input.limit)
                    && input
                        .before
                        .as_ref()
                        .is_none_or(|c| !c.epoch.is_empty() && c.seq <= 9_007_199_254_740_991))
                .then_some(Self::Items(input))
            }
            "getOutline" => {
                let input: HistoryInput = serde_json::from_value(input).ok()?;
                (!input.session_id.is_empty()).then_some(Self::Outline(input))
            }
            "getItemBodies" => {
                let input: BodiesInput = serde_json::from_value(input).ok()?;
                (!input.history.session_id.is_empty()
                    && (1..=100).contains(&input.item_ids.len())
                    && input.item_ids.iter().all(|id| !id.is_empty()))
                .then_some(Self::Bodies(input))
            }
            _ => None,
        }
    }

    /// True when the answer says whether one of these chats is running.
    pub fn asks_if_live<'a>(&self, mut chats: impl Iterator<Item = &'a str>) -> bool {
        match self {
            Self::List(_) => chats.next().is_some(),
            Self::Session(id) | Self::Queue(id) => chats.any(|chat| chat == id),
            Self::Items(_) | Self::Outline(_) | Self::Bodies(_) => false,
        }
    }

    /// `None` leaves the answer to Node, which never happens with `node_chatless`.
    fn read(
        &self,
        conn: &Connection,
        live: &LiveSessions,
        node_chatless: bool,
    ) -> rusqlite::Result<Option<Value>> {
        let reset = |reason: &str| -> rusqlite::Result<Option<Value>> {
            Ok(node_chatless.then(|| json!({ "ok": false, "reset": reason })))
        };
        let result = match self {
            Self::List(input) => {
                let rows = chat_db::list_sessions(
                    conn,
                    input.workspace_id.as_deref(),
                    input.query.as_deref(),
                    input.limit,
                )?;
                let entries: Vec<Value> = rows
                    .into_iter()
                    .map(|row| {
                        let terminal = live.get(&row.session_id);
                        let mut entry = json!(row);
                        entry["live"] = json!(terminal.is_some());
                        entry["terminalId"] = json!(terminal.and_then(Option::as_ref));
                        entry
                    })
                    .collect();
                json!(entries)
            }
            Self::Session(id) => {
                let is_live = live.contains_key(id);
                let Some(mut row) = chat_db::read_session_row(conn, id)? else {
                    return Ok(node_chatless
                        .then(|| json!({ "live": false, "session": null, "cursor": null })));
                };
                let Some(snapshot) = chat_db::reduce_journal(conn, id, &row.epoch)? else {
                    return Ok(node_chatless
                        .then(|| json!({ "live": is_live, "session": row, "cursor": null })));
                };
                // Node may backfill this projection while reading its journal cursor.
                if row.harness_session_id.is_none() && snapshot.harness_session_id.is_some() {
                    if !node_chatless {
                        return Ok(None);
                    }
                    row.harness_session_id = snapshot.harness_session_id.clone();
                }
                let seq = snapshot.cursor.as_ref().map_or(0, |cursor| cursor.seq);
                let mut result = json!({ "live": is_live, "session": row,
                    "cursor": { "epoch": row.epoch, "seq": seq } });
                if row.status == "dead"
                    && let Some(error) = chat_db::last_error_notice(&snapshot)
                {
                    result["lastError"] = json!(error);
                }
                if let Some(to) = snapshot.session.as_ref().and_then(|s| s.get("movedTo")) {
                    result["movedTo"] = to.clone();
                }
                result
            }
            Self::Queue(id) => match chat_db::read_session_row(conn, id)? {
                Some(row) if live.contains_key(id) => crate::chat_journal::queue_state(conn, &row)?,
                _ => json!({ "live": false, "paused": false, "prompts": [] }),
            },
            Self::Items(input) => {
                let id = &input.history.session_id;
                let PageResult::Ok {
                    mut envelopes,
                    next_before,
                } = chat_db::read_page(conn, id, input.before.as_ref(), input.limit)?
                else {
                    let row = chat_db::read_session_row(conn, id)?;
                    return reset(match (row, &input.before) {
                        (None, _) => "session_not_found",
                        (Some(row), Some(before)) if row.epoch != before.epoch => "epoch_changed",
                        (Some(_), Some(_)) => "invalid_cursor",
                        (Some(_), None) => "journal_missing",
                    });
                };
                if !input.history.nested_subagents
                    && let Some(row) = chat_db::read_session_row(conn, id)?
                {
                    let tree = SubagentTree::load(conn, id, &row.epoch)?;
                    envelopes.retain(|envelope| !tree.hidden_from_flat_view(envelope));
                }
                json!({ "ok": true, "envelopes": envelopes, "nextBefore": next_before })
            }
            Self::Outline(input) | Self::Bodies(BodiesInput { history: input, .. }) => {
                let id = &input.session_id;
                let Some(row) = chat_db::read_session_row(conn, id)? else {
                    return reset("session_not_found");
                };
                let tree = if input.nested_subagents {
                    SubagentTree::default()
                } else {
                    SubagentTree::load(conn, id, &row.epoch)?
                };
                let Some(snapshot) = chat_db::reduce_journal(conn, id, &row.epoch)? else {
                    return reset("journal_missing");
                };
                match self {
                    Self::Bodies(bodies) => {
                        json!({ "ok": true, "items": chat_db::item_bodies(&snapshot, &tree, &bodies.item_ids, input.nested_subagents) })
                    }
                    _ => {
                        let Some(outline) =
                            chat_db::outline_snapshot(&snapshot, &tree, input.nested_subagents)
                        else {
                            return reset("journal_missing");
                        };
                        json!({ "ok": true, "outline": outline })
                    }
                }
            }
        };
        Ok(Some(result))
    }
}

/// One answer per query, `None` where Node must give it.
pub async fn answer(
    host_db_path: Option<&Path>,
    queries: Vec<Query>,
    live: LiveSessions,
    node_chatless: bool,
) -> Option<Vec<Option<Value>>> {
    chat_db::read_chat_db(host_db_path, move |conn| {
        queries
            .iter()
            .map(|query| {
                let data = query.read(conn, &live, node_chatless)?;
                Ok(data.map(|data| json!({ "result": { "data": data } })))
            })
            .collect()
    })
    .await
}
