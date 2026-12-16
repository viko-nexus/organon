//! Conversations the agent had outside Organon (`claude --resume`): the agent replays one as it
//! opens it, and the replay becomes the history of a new chat.

use super::{MAX_SESSIONS, NativeChat, Start, TurnStream, now, session_patch, write};
use crate::chat_journal::Session;
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};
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
        let _serial = self.resumes.lock().await;
        let native_id = of_session.2.clone();
        let known = write(self.db.clone(), move |journal| {
            let (scope, harness, native_id) = &of_session;
            journal.any_on_agent_session(scope, harness, native_id)
        })
        .await?;
        ensure!(
            !known
                .iter()
                .any(|row| crate::chat_journal::rust_owned(&row.session_id)),
            "This conversation just opened in another chat"
        );
        if !known.is_empty()
            || self.check_room(MAX_SESSIONS).await.is_err()
            || self.leaves_to_node(&start).await
        {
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
            Err(error) => {
                eprintln!("[native-chat] Node opens a conversation instead: {error:#}");
                return Ok(None);
            }
        };
        if !self.node_lets_go(&start).await {
            return Ok(None);
        }
        self.open_chat(ready, history, command, start, title)
            .await
            .map(Some)
    }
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
    let mut turns = Vec::new();
    let mut current = turn()?;
    for frame in replay {
        if let Some(patch) = session_patch(frame, native_id) {
            title = patch["title"].as_str().map(str::to_owned).or(title);
            continue;
        }
        let params = &frame["params"];
        let update = &params["update"];
        if params["sessionId"] != native_id || update["sessionUpdate"] != "user_message_chunk" {
            current.update(frame).await?;
            continue;
        }
        // shortcut: images the person sent are left out; keep them once the chat can store them.
        let Some(text) = update["content"]["text"]
            .as_str()
            .filter(|text| !text.is_empty() && !hidden(text))
        else {
            continue;
        };
        if !(current.open && current.kind == "user_message") {
            turns.push(finished(current).await?);
            current = turn()?;
        }
        current
            .append("user_message", text, update["messageId"].as_str())
            .await?;
    }
    turns.push(finished(current).await?);
    turns.retain(|(_, _, items)| !items.is_empty());

    let count: usize = turns.iter().map(|(_, _, items)| items.len() + 1).sum();
    let mut at = now() - i64::try_from(count)?;
    let mut events = Vec::with_capacity(count);
    for (id, usage, items) in turns {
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
        let frames: Vec<Arc<Value>> = [
            said("user_message_chunk", "<organon-context>memory</organon-context>"),
            said("user_message_chunk", "Fix "),
            said("user_message_chunk", "it"),
            said("agent_thought_chunk", "hm"),
            said("agent_message_chunk", "Look"),
            said("agent_message_chunk", "ing"),
            json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Read","kind":"read","status":"completed"}),
            json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"Task","status":"pending","_meta":{"claudeCode":{"toolName":"Agent"}}}),
            json!({"sessionUpdate":"usage_update","used":10,"size":100}),
            said("agent_message_chunk", "Done"),
            json!({"sessionUpdate":"session_info_update","title":"Fix it"}),
            said("user_message_chunk", "Thanks"),
        ]
        .into_iter()
        .map(|update| {
            Arc::new(json!({"method":"session/update","params":{"sessionId":"n","update":update}}))
        })
        .collect();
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
                "tool Task canceled",
                "agent_message Done",
                "turn completed",
                "user Thanks",
            ]
        );
        assert_eq!(events[0]["turn"]["sessionUsage"]["contextUsed"], 10);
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
