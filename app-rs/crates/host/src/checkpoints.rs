//! Snapshots of the worktree around each turn of a chat this host runs, for the turn's changes
//! card and its Undo. What ran beside a turn is read from `chat.db`, where both hosts write their
//! turns; host-service is told of this host's turns, since it marks its own chats' from memory.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    task::Poll,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use tokio::{
    sync::{RwLock, mpsc},
    time::{Instant, timeout_at},
};

use crate::{
    bridge::{Bridge, Message},
    chat_db::{self, ChatSessionRow},
    chat_journal::rust_owned,
    native_chat::now,
};

mod git;

/// A prompt waits on its snapshot; a tree too large to snapshot in this time goes without.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);

/// Snapshots and Undo run one at a time in a worktree, in the order asked, and reads of settled
/// turns side by side. So a prompt's snapshot never starts before the last turn's has finished.
// shortcut: host-service does not wait here, so a prompt to one of its chats in the moment an Undo
// runs could snapshot it half done. It goes when every chat runs in this host.
static WORKTREES: LazyLock<Mutex<HashMap<PathBuf, Arc<RwLock<()>>>>> =
    LazyLock::new(Mutex::default);

fn turn_taking(cwd: &Path) -> Arc<RwLock<()>> {
    let mut worktrees = match WORKTREES.lock() {
        Ok(worktrees) => worktrees,
        Err(poisoned) => poisoned.into_inner(),
    };
    worktrees.entry(cwd.to_path_buf()).or_default().clone()
}

/// A chat's worktree, and every workspace on it.
struct Place {
    cwd: PathBuf,
    workspaces: Vec<String>,
}

async fn place(db: &Path, workspace: &str) -> Option<Place> {
    let (db, workspace) = (db.to_path_buf(), workspace.to_owned());
    let read = move || -> Result<Option<Place>> {
        let host = crate::db::open_read_only(&db)?;
        let Some(cwd) = host
            .query_row(
                "select worktree_path from workspaces where id = ?1",
                [&workspace],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let workspaces = host
            .prepare("select id from workspaces where worktree_path = ?1")?
            .query_map([&cwd], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(Place {
            cwd: cwd.into(),
            workspaces,
        }))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(place)) => place,
        Ok(Err(error)) => {
            failed(&error);
            None
        }
        Err(_) => None,
    }
}

fn failed(error: &anyhow::Error) {
    eprintln!("[checkpoints] {error:#}");
}

fn in_a_turn(row: &ChatSessionRow) -> bool {
    matches!(row.status.as_str(), "running" | "awaiting_input")
}

fn chats(conn: &Connection, workspaces: &[String]) -> rusqlite::Result<Vec<ChatSessionRow>> {
    let mut rows = Vec::new();
    for workspace in workspaces {
        rows.extend(chat_db::list_sessions(
            conn,
            Some(workspace),
            None,
            usize::MAX,
        )?);
    }
    Ok(rows)
}

/// Whether one of these chats still runs. host-service can leave the row of a chat it stopped as
/// running, so it is asked about its own.
async fn any_runs(chats: &[String], bridge: Option<&Bridge>) -> bool {
    if chats.iter().any(|id| rust_owned(id)) {
        return true;
    }
    match bridge {
        Some(bridge) if !chats.is_empty() => match bridge.live_chats().await {
            Some(live) => chats.iter().any(|id| live.contains_key(id)),
            None => true,
        },
        _ => !chats.is_empty(),
    }
}

/// Whether another chat ran a turn in the worktree since `since`. What cannot be read counts as
/// one, since Undo would then take that chat's edits back too.
async fn others_worked(
    db: &Path,
    bridge: Option<&Bridge>,
    workspaces: Vec<String>,
    session: String,
    since: i64,
) -> bool {
    let read = chat_db::read_chat_db(Some(db), move |conn| {
        let mut running = Vec::new();
        for row in chats(conn, &workspaces)? {
            if row.session_id == session {
                continue;
            }
            if in_a_turn(&row) {
                running.push(row.session_id.clone());
            }
            if row.updated_at >= since && ran_since(conn, &row, since)? {
                return Ok(None);
            }
        }
        Ok(Some(running))
    });
    match read.await {
        Some(Some(running)) => any_runs(&running, bridge).await,
        _ => true,
    }
}

/// Whether a turn of the chat began or ended since `since`.
fn ran_since(conn: &Connection, row: &ChatSessionRow, since: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "select exists(select 1 from chat_journal
          where session_id = ?1 and epoch = ?2 and ts >= ?3
            and json_extract(event_json, '$.type') = 'turn'
            and coalesce(json_extract(event_json, '$.turn.completedAtMs'), ts) >= ?3)",
        params![row.session_id, row.epoch, since],
        |found| found.get(0),
    )
}

/// The snapshots around one chat's turns.
pub(crate) struct Checkpoints {
    db: PathBuf,
    bridge: Option<Bridge>,
    session: String,
    workspace: String,
    /// Turns told to host-service, in order.
    told: Option<mpsc::UnboundedSender<Value>>,
}

impl Checkpoints {
    pub(crate) fn new(
        db: PathBuf,
        bridge: Option<Bridge>,
        session: String,
        workspace: String,
    ) -> Self {
        let told = bridge.clone().filter(Bridge::runs_chats).map(|bridge| {
            let (send, mut steps) = mpsc::unbounded_channel();
            let (session_id, workspace_id) = (session.clone(), workspace.clone());
            tokio::spawn(async move {
                while let Some(checkpoint) = steps.recv().await {
                    let message = Message::Checkpoint {
                        session_id: session_id.clone(),
                        workspace_id: workspace_id.clone(),
                        checkpoint,
                    };
                    if let Err(error) = bridge.publish(&[message]).await {
                        failed(&error);
                    }
                }
            });
            send
        });
        Self {
            db,
            bridge,
            session,
            workspace,
            told,
        }
    }

    fn tell(&self, step: Value) {
        if let Some(told) = &self.told {
            let _ = told.send(step);
        }
    }

    /// Told before the prompt's snapshot, and for a turn without one too: it may overlap a turn of
    /// host-service's. `before` is null, since host-service takes no snapshot for it.
    pub(crate) fn turn_started(&self, turn: &str) {
        self.tell(json!({"step":"turnStarted","turnId":turn,"before":null}));
    }

    /// Snapshots the worktree before a prompt. Returns when it began, or `None` when there is no
    /// snapshot in time.
    pub(crate) async fn capture(&self, turn: &str) -> Option<i64> {
        let (began, until) = (now(), Instant::now() + CAPTURE_TIMEOUT);
        let place = place(&self.db, &self.workspace).await?;
        let (session, turn) = (self.session.clone(), turn.to_owned());
        // A task, so that a turn stopped meanwhile does not kill git while it holds its lock.
        let work = tokio::spawn(async move {
            let _alone = timeout_at(until, turn_taking(&place.cwd).write_owned()).await?;
            git::begin(&place.cwd, &session, &turn, until).await
        });
        match timeout_at(until, work).await.ok()?.ok()? {
            Ok(taken) => taken.then_some(began),
            Err(error) => {
                failed(&error);
                None
            }
        }
    }

    /// `began` is what `capture` returned. Returns once the snapshot has its place in line, without
    /// waiting for what other chats do in the worktree: a read of the turn's changes, which the
    /// desktop asks for as soon as the turn ends, comes after it.
    /// `anchor`, the agent's session and the turn's first tool call, finds it after a resume.
    pub(crate) async fn turn_settled(
        &self,
        turn: &str,
        began: Option<i64>,
        anchor: Option<(String, String)>,
    ) {
        self.tell(json!({"step":"turnSettled","turnId":turn}));
        let Some(began) = began else { return };
        let Some(Place { cwd, workspaces }) = place(&self.db, &self.workspace).await else {
            return;
        };
        let mut in_line = Box::pin(turn_taking(&cwd).write_owned());
        let alone = futures_util::poll!(&mut in_line);
        let (db, bridge) = (self.db.clone(), self.bridge.clone());
        let (session, turn) = (self.session.clone(), turn.to_owned());
        tokio::spawn(async move {
            let _alone = match alone {
                Poll::Ready(alone) => alone,
                Poll::Pending => in_line.await,
            };
            let shared =
                others_worked(&db, bridge.as_ref(), workspaces, session.clone(), began).await;
            if let Err(error) = git::settle(&cwd, &session, &turn, shared, anchor).await {
                failed(&error);
            }
        });
    }
}

/// The chat and turn a call names, and its worktree. The inner `None` is a chat that is not in the
/// workspace the call names.
async fn asked(db: &Path, input: &Value) -> Result<Option<(git::Turn, Place)>> {
    let text = |key: &str| {
        input[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .with_context(|| format!("Invalid {key}"))
    };
    let (session, turn, workspace) = (text("sessionId")?, text("turnId")?, text("workspaceId")?);
    let items = match input.get("anchorItemIds") {
        Some(_) => texts(input, "anchorItemIds")?,
        None => Vec::new(),
    };
    ensure!(items.len() <= 100, "Invalid anchorItemIds");
    let id = session.clone();
    let row = chat_db::read_chat_db(Some(db), move |conn| chat_db::read_session_row(conn, &id))
        .await
        .context("The chat could not be read")?;
    let Some(row) = row.filter(|row| row.scope_id == workspace) else {
        return Ok(None);
    };
    let place = place(db, &workspace)
        .await
        .context("The chat's workspace could not be read")?;
    let turn = git::Turn {
        session,
        turn,
        harness_session: row.harness_session_id,
        items,
    };
    Ok(Some((turn, place)))
}

fn texts(input: &Value, key: &str) -> Result<Vec<String>> {
    input[key]
        .as_array()
        .and_then(|values| {
            let text = |value: &Value| value.as_str().filter(|t| !t.is_empty()).map(str::to_owned);
            values.iter().map(text).collect()
        })
        .with_context(|| format!("Invalid {key}"))
}

/// `getTurnChanges`: null when the turn has no snapshots.
pub(crate) async fn changes(db: &Path, bridge: Option<&Bridge>, input: &Value) -> Result<Value> {
    let live = match input.get("live") {
        Some(live) => live.as_bool().context("Invalid live")?,
        None => false,
    };
    let Some((turn, Place { cwd, workspaces })) = asked(db, input).await? else {
        return Ok(Value::Null);
    };
    let session = turn.session.clone();
    let read = tokio::spawn(async move {
        let worktree = turn_taking(&cwd);
        if live {
            let _alone = worktree.write_owned().await;
            git::changes(&cwd, &turn, true).await
        } else {
            let _beside = worktree.read_owned().await;
            git::changes(&cwd, &turn, false).await
        }
    });
    let Some(mut changes) = read.await?? else {
        return Ok(Value::Null);
    };
    if changes.live && !changes.shared {
        changes.shared =
            others_worked(db, bridge, workspaces, session, changes.captured_at_ms).await;
    }
    Ok(serde_json::to_value(changes)?)
}

/// `undoTurnFiles`: puts `paths` back as the turn found them. Refused while a chat works there.
pub(crate) async fn undo(db: &Path, bridge: Option<&Bridge>, input: &Value) -> Result<Value> {
    let paths = texts(input, "paths")?;
    ensure!(!paths.is_empty(), "Invalid paths");
    let Some((turn, Place { cwd, workspaces })) = asked(db, input).await? else {
        return Ok(serde_json::to_value(git::Undo::refused("missing"))?);
    };
    let (db, bridge) = (db.to_path_buf(), bridge.cloned());
    // A task: a caller that goes away must not leave the files half put back.
    let undone = tokio::spawn(async move {
        let _alone = turn_taking(&cwd).write_owned().await;
        let running = chat_db::read_chat_db(Some(&db), move |conn| {
            let rows = chats(conn, &workspaces)?;
            let running = rows.into_iter().filter(in_a_turn);
            Ok(running.map(|row| row.session_id).collect::<Vec<_>>())
        })
        .await
        .context("The worktree's chats could not be read")?;
        if any_runs(&running, bridge.as_ref()).await {
            return Ok(git::Undo::refused("busy"));
        }
        git::undo(&cwd, &turn, &paths).await
    });
    Ok(serde_json::to_value(undone.await??)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "rust:00000000-1234-4234-8234-123456789abc";

    /// With no original a chat it left running runs nowhere, so a turn beside it is not shared
    /// and Undo is not refused for it (7-8c-0).
    #[tokio::test]
    async fn host_only_counts_no_chat_of_the_original_as_running() {
        let original = ["node-chat".to_string()];
        let alone = Bridge::new("http://127.0.0.1:9", "s".into(), reqwest::Client::new());
        assert!(!any_runs(&original, Some(&alone.clone().host_only())).await);
        // Its own chats still count.
        assert!(any_runs(&[CHAT.to_string()], Some(&alone.clone().host_only())).await);
        // With an original that does not answer, what cannot be read counts as running.
        assert!(any_runs(&original, Some(&alone)).await);
    }

    #[tokio::test]
    async fn a_turn_ends_without_waiting_for_the_worktree_and_its_card_comes_after() {
        let dir = tempfile::tempdir().unwrap();
        let (db, cwd) = (dir.path().join("host.db"), dir.path().join("work"));
        std::fs::create_dir(&cwd).unwrap();
        let init = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&cwd)
            .status();
        assert!(init.unwrap().success());
        let host = Connection::open(&db).unwrap();
        host.execute_batch("create table workspaces (id text, worktree_path text)")
            .unwrap();
        host.execute(
            "insert into workspaces values ('w', ?1)",
            [cwd.to_str().unwrap()],
        )
        .unwrap();
        let chat = Connection::open(dir.path().join("chat.db")).unwrap();
        chat.execute_batch(&format!(
            "create table chat_sessions_local (session_id text, scope_id text, harness text,
                harness_session_id text, agent_config_id text, epoch text, status text, title text,
                queued_count integer default 0, updated_at integer, closed_at integer,
                closed_by_user integer);
             create table chat_journal (session_id text, epoch text, seq integer, ts integer, event_json text);
             insert into chat_sessions_local (session_id, scope_id, harness, epoch, status, updated_at)
             values ('{CHAT}', 'w', 'claude-acp', 'e', 'idle', 1);"
        ))
        .unwrap();
        let checkpoints = Checkpoints::new(db.clone(), None, CHAT.into(), "w".into());
        let began = checkpoints.capture("t").await;
        assert!(began.is_some());
        std::fs::write(cwd.join("a.txt"), "agent").unwrap();

        let other = turn_taking(&cwd).write_owned().await;
        let settled = checkpoints.turn_settled("t", began, None);
        tokio::time::timeout(Duration::from_secs(5), settled)
            .await
            .expect("the turn ends while another chat has the worktree");
        let input = json!({"sessionId":CHAT,"workspaceId":"w","turnId":"t"});
        let card = changes(&db, None, &input);
        let free = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(other);
        };
        let (card, ()) = tokio::join!(card, free);
        assert_eq!(card.unwrap()["files"][0]["path"], "a.txt");
    }
}
