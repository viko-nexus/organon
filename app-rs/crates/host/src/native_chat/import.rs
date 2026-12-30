//! Conversations the agent had outside Organon (`claude --resume`): the agent replays one as it
//! opens it, and the replay becomes the history of a new chat.

use super::background::{child_item, child_status, end_state, name};
use super::{Connected, LIST, NativeChat, Start, TurnStream, now, session_patch, write};
use crate::chat_journal::Session;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::broadcast;

impl NativeChat {
    /// Opens an agent session no chat of this workspace holds. `None` leaves it to Node.
    pub(super) async fn import(&self, command: &str, mut start: Start) -> Result<Option<Value>> {
        let Some(resume) = start.resume.as_ref().filter(|r| r.replaces.is_none()) else {
            return Ok(None);
        };
        let of_session = (
            start.workspace.clone(),
            start.harness.clone(),
            resume.native_id.clone(),
        );
        if !self.serves(&json!(start.harness), false) || !self.node_lets_go(&start).await {
            return Ok(None);
        }
        let serial = self.resumes.lock().await;
        let native_id = of_session.2.clone();
        let known = write(self.db.clone(), move |journal| {
            let (scope, harness, native_id) = &of_session;
            journal.any_on_agent_session(scope, harness, native_id)
        })
        .await?;
        if known
            .iter()
            .any(|row| crate::chat_journal::rust_owned(&row.session_id))
        {
            // It opened here meanwhile, so this is that chat.
            drop(serial);
            return Box::pin(self.resume_once(command, start)).await;
        }
        let elsewhere = self
            .sessions
            .lock()
            .await
            .values()
            .any(|live| live.native_id == native_id && !live.commands.is_closed());
        ensure!(
            !elsewhere,
            "This conversation is running in another workspace. Close it there before opening it here."
        );
        // Node may have opened it during the wait.
        if !known.is_empty() || !self.node_lets_go(&start).await {
            return Ok(None);
        }
        let slot = match self.branch_room(command, None).await {
            Ok(slot) => slot,
            // With no chat to stop, refused as a resume at the cap is (D-119's fallback A).
            Err(full) if (self.evict && self.fork_import_evict) || self.no_node_fallback => {
                return Err(full);
            }
            Err(_) => return Ok(None),
        };
        if self.leaves_to_node(&start).await {
            return Ok(None);
        }
        start.keep_replay = true;
        let opened = async {
            let mut ready = self.launch(&start, true).await?;
            ensure!(!ready.2.lost, "the agent has no such conversation");
            let replay = std::mem::take(&mut ready.2.replay);
            Ok((ready, history(&replay, &native_id).await?))
        };
        // Nothing is written yet, so Node can open it as before and say what is wrong.
        let (ready, (history, title)) = match opened.await {
            Ok(opened) => opened,
            Err(error) if self.no_node_fallback => return Err(error),
            Err(error) => {
                eprintln!("[native-chat] Node opens a conversation instead: {error:#}");
                return Ok(None);
            }
        };
        if !self.node_lets_go(&start).await {
            return Ok(None);
        }
        let mut ready = ready;
        ready.2.slot = slot;
        self.open_chat(ready, history, command, start, title)
            .await
            .map(Some)
    }

    /// `discoverSessions`: one page of the conversations the agent has in the workspace's folder,
    /// outside Organon too. `None` leaves the call to Node, which `no_node_fallback` never does.
    pub(crate) async fn discover(&self, input: &Value) -> Option<Value> {
        let page = self.discover_page(input).await;
        page.or_else(|| {
            self.no_node_fallback
                .then(|| json!({"supported":false,"sessions":[]}))
        })
    }

    async fn discover_page(&self, input: &Value) -> Option<Value> {
        let text = |key: &str| match input.get(key) {
            None => Some(None),
            Some(value) => value
                .as_str()
                .filter(|v| !v.is_empty())
                .map(|v| Some(v.to_owned())),
        };
        let start = Start {
            harness: text("harness")??,
            workspace: text("workspaceId")??,
            agent_config_id: text("agentConfigId")?,
            ..Start::default()
        };
        let cursor = text("cursor")?;
        if !self.serves(&json!(start.harness), false) || self.leaves_to_node(&start).await {
            return None;
        }
        // shortcut: each page starts an agent of its own, as Node's does for a chat it does not
        // run; ask a running one when the picker feels slow.
        let page = async { listed(&self.connect(&start).await?, cursor.as_deref()).await };
        page.await
            .inspect_err(|error| eprintln!("[native-chat] Node lists conversations: {error:#}"))
            .ok()
    }
}

async fn listed(connected: &Connected<'_>, cursor: Option<&str>) -> Result<Value> {
    if connected.init["agentCapabilities"]["sessionCapabilities"]["list"].is_null() {
        return Ok(json!({"supported":false,"sessions":[]}));
    }
    let mut params = json!({"cwd":connected.cwd});
    if let Some(cursor) = cursor {
        params["cursor"] = json!(cursor);
    }
    let answer = connected.acp.request("session/list", params, LIST).await?;
    let real = std::fs::canonicalize(&connected.cwd).ok();
    let mut sessions = Vec::new();
    for session in answer["sessions"]
        .as_array()
        .context("session/list answered no conversations")?
    {
        let (Some(id), Some(cwd)) = (name(&session["sessionId"]), name(&session["cwd"])) else {
            bail!("session/list answered a conversation without its ID or folder");
        };
        // An agent may list every folder it worked in.
        if Path::new(cwd) != connected.cwd && Some(Path::new(cwd)) != real.as_deref() {
            continue;
        }
        let mut entry = json!({"sessionId":id,"cwd":cwd});
        for key in ["title", "updatedAt"] {
            if let Some(value) = session[key].as_str().filter(|v| !v.is_empty()) {
                entry[key] = json!(value);
            }
        }
        sessions.push(entry);
    }
    let mut page = json!({"supported":true,"sessions":sessions});
    if let Some(next) = answer["nextCursor"].as_str().filter(|v| !v.is_empty()) {
        page["nextCursor"] = json!(next);
    }
    Ok(page)
}

/// The journal events of a replay, and the conversation's title. As in Node's adapter, each
/// message of the person starts a turn, and starts strictly increase, since readers sort by them.
async fn history(replay: &[Arc<Value>], native_id: &str) -> Result<(Vec<Value>, Option<String>)> {
    let session = Arc::new(Session {
        id: String::new(),
        epoch: String::new(),
    });
    let (events, _) = broadcast::channel(1);
    let turn = || -> Result<TurnStream> {
        let id = crate::js::random_uuid().context("could not mint turn ID")?;
        let mut turn = TurnStream::new(Path::new(""), &session, &events, native_id, &id);
        turn.replay = Some(Vec::new());
        Ok(turn)
    };
    let mut title = None;
    let mut turns = vec![turn()?];
    let mut children = HashMap::<&str, TurnStream>::new();
    let mut ends = HashMap::new();
    for frame in replay {
        if let Some(patch) = session_patch(frame, native_id) {
            title = patch["title"].as_str().map(str::to_owned).or(title);
            continue;
        }
        let params = &frame["params"];
        let update = &params["update"];
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        let from = params["sessionId"].as_str().unwrap_or_default();
        let last = turns.len() - 1;
        if kind == "subagent_state_update" {
            if let (Some(child), Some(state)) =
                (name(&update["subagentSessionId"]), end_state(update))
            {
                ends.insert(format!("subagent:{child}"), child_status(state));
            }
            continue;
        }
        if from == native_id && kind == "user_message_chunk" {
            // shortcut: images the person sent are left out; keep them once the chat can store them.
            let text = update["content"]["text"].as_str();
            if text.is_some_and(|text| text.is_empty() || hidden(text)) {
                continue;
            }
            if !(turns[last].open && turns[last].kind == "user_message") {
                turns[last].close().await?;
                turns.push(turn()?);
            }
            if let (Some(text), Some(current)) = (text, turns.last_mut()) {
                current
                    .append("user_message", text, update["messageId"].as_str())
                    .await?;
            }
            continue;
        }
        let starts = name(&update["subagentSessionId"])
            .filter(|id| *id != native_id && !children.contains_key(id));
        let stream = if from == native_id {
            // A call's result can come after the next message of the person.
            let tool = update["toolCallId"].as_str().unwrap_or_default();
            let at = turns.iter().position(|turn| turn.tools.contains_key(tool));
            &mut turns[at.unwrap_or(last)]
        } else if let Some(child) = children.get_mut(from) {
            child
        } else {
            continue;
        };
        if kind != "subagent_spawned" {
            stream.update(frame).await?;
        } else if let Some(id) = starts {
            stream.close().await?;
            stream.record(child_item(id, update)).await?;
            let mut work = TurnStream::new(Path::new(""), &session, &events, id, &stream.turn);
            work.replay = Some(Vec::new());
            work.belongs_to(id);
            children.insert(id, work);
        }
    }
    let mut under = HashMap::new();
    for work in children.into_values() {
        let owner = work.child.clone().context("no sub-agent")?;
        under.insert(owner, finished(work).await?.2);
    }
    let mut past = Vec::new();
    for turn in turns {
        let (id, usage, items) = finished(turn).await?;
        let mut waiting: Vec<Value> = items.into_iter().rev().collect();
        let mut items = Vec::new();
        while let Some(mut item) = waiting.pop() {
            let owner = item["id"].as_str().unwrap_or_default();
            if let Some(work) = under.remove(owner) {
                item["status"] = json!(ends.get(owner).unwrap_or(&"canceled"));
                item["completedAtMs"] = json!(now());
                waiting.extend(work.into_iter().rev());
            }
            items.push(item);
        }
        if !items.is_empty() {
            past.push((id, usage, items));
        }
    }

    let count: usize = past.iter().map(|(_, _, items)| items.len() + 1).sum();
    let mut at = now() - i64::try_from(count)?;
    let mut events = Vec::with_capacity(count);
    for (id, usage, items) in past {
        let mut turn = json!({"id":id,"status":"completed","startedAtMs":at,
            "completedAtMs":at + i64::try_from(items.len())?});
        turn.as_object_mut().context("no turn")?.extend(usage);
        events.push(json!({"type":"turn","turn":turn}));
        for mut item in items {
            at += 1;
            item["startedAtMs"] = json!(at);
            if !item["completedAtMs"].is_null() {
                item["completedAtMs"] = json!(at);
            }
            events.push(json!({"type":"item","turnId":id,"item":item}));
        }
        at += 1;
    }
    Ok((events, title))
}

/// A turn's ID, its context usage and its items, none of them still running.
async fn finished(mut turn: TurnStream) -> Result<(String, Map<String, Value>, Vec<Value>)> {
    turn.close().await?;
    turn.settle_tools("canceled").await;
    turn.end_compactions().await?;
    let usage = turn.usage(&Value::Null);
    Ok((turn.turn, usage, turn.replay.unwrap_or_default()))
}

/// `isHiddenText`: context Organon itself added to a prompt.
fn hidden(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("<organon-context>") && text.ends_with("</organon-context>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_replay_becomes_turns_in_the_order_they_happened() {
        let said = |kind: &str, text: &str| json!({"sessionUpdate":kind,"content":{"type":"text","text":text}});
        let mut frames: Vec<Arc<Value>> = [
            said("user_message_chunk", "<organon-context>memory</organon-context>"),
            said("user_message_chunk", "Fix "),
            said("user_message_chunk", "it"),
            said("agent_thought_chunk", "hm"),
            said("agent_message_chunk", "Look"),
            said("agent_message_chunk", "ing"),
            json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Read","kind":"read","status":"completed"}),
            json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"Run","status":"pending"}),
            json!({"sessionUpdate":"subagent_spawned","subagentSessionId":"kid","name":"Look","task":"Look around"}),
            json!({"sessionUpdate":"usage_update","used":10,"size":100}),
            said("agent_message_chunk", "Done"),
            json!({"sessionUpdate":"session_info_update","title":"Fix it"}),
            said("user_message_chunk", "Thanks"),
            json!({"sessionUpdate":"tool_call_update","toolCallId":"b","status":"completed"}),
            said("agent_message_chunk", "Sure"),
            json!({"sessionUpdate":"user_message_chunk","content":{"type":"image","data":"","mimeType":"image/png"}}),
            said("agent_message_chunk", "Nice"),
            json!({"sessionUpdate":"subagent_state_update","subagentSessionId":"kid","state":"completed"}),
        ]
        .into_iter()
        .map(|update| {
            Arc::new(json!({"method":"session/update","params":{"sessionId":"n","update":update}}))
        })
        .collect();
        let spawned = |frame: &Arc<Value>| frame["params"]["update"]["subagentSessionId"] == "kid";
        let at = frames.iter().position(spawned).unwrap() + 1;
        frames.insert(
            at,
            Arc::new(
                json!({"method":"session/update","params":{"sessionId":"kid",
                "update":said("agent_message_chunk", "Found")}}),
            ),
        );
        let (events, title) = history(&frames, "n").await.unwrap();
        assert_eq!(title.as_deref(), Some("Fix it"));
        let shown: Vec<String> = events
            .iter()
            .map(|event| match event["item"]["kind"].as_str() {
                None => format!("turn {}", event["turn"]["status"].as_str().unwrap()),
                Some("user_message") => {
                    format!(
                        "user {}",
                        event["item"]["content"][0]["text"].as_str().unwrap()
                    )
                }
                Some("tool_call") => format!(
                    "tool {} {}",
                    event["item"]["title"].as_str().unwrap(),
                    event["item"]["status"].as_str().unwrap()
                ),
                Some(kind) => format!("{kind} {}", event["item"]["text"].as_str().unwrap()),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "turn completed",
                "user Fix it",
                "reasoning hm",
                "agent_message Looking",
                "tool Read completed",
                "tool Run completed",
                "tool Look completed",
                "agent_message Found",
                "agent_message Done",
                "turn completed",
                "user Thanks",
                "agent_message Sure",
                "turn completed",
                "agent_message Nice",
            ]
        );
        assert_eq!(events[0]["turn"]["sessionUsage"]["contextUsed"], 10);
        assert_eq!(events[7]["item"]["parentItemId"], "subagent:kid");
        let starts: Vec<i64> = events
            .iter()
            .filter_map(|e| {
                e["item"]["startedAtMs"]
                    .as_i64()
                    .or(e["turn"]["startedAtMs"].as_i64())
            })
            .collect();
        assert!(
            starts.windows(2).all(|pair| pair[0] < pair[1]),
            "{starts:?}"
        );
        assert!(history(&[], "n").await.unwrap().0.is_empty());
    }
}
