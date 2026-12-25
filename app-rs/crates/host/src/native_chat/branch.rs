//! A new chat that carries on from another one: `forkSession` copies it whole, and `rewindSession`
//! holds what came before one message and sends that message again, edited.

use super::{
    Launched, MAX_SESSIONS, NativeChat, Resume, Start, TRANSLATED_START, command_id, now,
    select_option, string, user_content, write,
};
use crate::acp_stdio::AcpStdio;
use crate::chat_journal::{CreateReceipt, Transcript};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::sync::Arc;

impl NativeChat {
    /// `null` when the agent cannot copy its conversation; the caller then shows the chat it has.
    pub(super) async fn branch(
        self: Arc<Self>,
        id: String,
        rewind: bool,
        input: Value,
    ) -> Result<Value> {
        let command = command_id(&input)?.to_owned();
        ensure!(
            self.workspace_of(&id).await.as_deref() == input["workspaceId"].as_str(),
            "Chat session {id} not found in this workspace"
        );
        let lookup = command.clone();
        match write(self.db.clone(), move |j| j.claim_create(&lookup, now())).await? {
            CreateReceipt::Rust(chat) => {
                return Ok(json!({"sessionId":chat.id,"epoch":chat.epoch}));
            }
            CreateReceipt::Node => bail!("This command already made another chat"),
            CreateReceipt::Claimed => {}
        }
        let made = if rewind {
            self.rewind(&id, &command, &input).await.map(Some)
        } else {
            self.fork(&id, &command, &input).await
        };
        if !matches!(made, Ok(Some(_))) {
            // Nothing is dropped once the new chat owns the receipt.
            write(self.db.clone(), move |j| j.drop_create(&command)).await?;
        }
        Ok(made?.unwrap_or(Value::Null))
    }

    async fn fork(&self, id: &str, command: &str, input: &Value) -> Result<Option<Value>> {
        let (mut start, title) = self.start_like(id).await?;
        if input
            .get("harness")
            .is_some_and(|harness| *harness != start.harness)
        {
            return Ok(None);
        }
        ensure!(
            self.live_ids().await.iter().any(|live| live == id),
            "This chat's agent is not running"
        );
        let slot = self.branch_room(command, Some(id)).await?;
        // Read first: what is said while the agent makes its copy is not in that copy.
        let history = self.transcript(id, None).await?.events;
        let Some(native_id) = self.copy_agent_session(id, None).await? else {
            return Ok(None);
        };
        if let Some(terminal) = input.get("terminalId") {
            start.terminal_id = Some(terminal.as_str().context("Invalid terminalId")?.to_owned());
        }
        start.resume = Some(Resume {
            native_id,
            replaces: None,
            default_account: false,
        });
        let (chat, _) = self
            .open_branch(history, command, start, title, true, slot)
            .await?;
        Ok(Some(chat))
    }

    /// An agent that can cut its copy at a message goes on from there. Any other is told the
    /// conversation in a hidden part of the prompt.
    async fn rewind(&self, id: &str, command: &str, input: &Value) -> Result<Value> {
        let text = |key: &str| match input.get(key) {
            None => Ok(None),
            Some(_) => string(input, key).map(|value| Some(value.to_owned())),
        };
        let item = string(input, "itemId")?.to_owned();
        let prompt = json!({"type":"text","text":input["prompt"]});
        let handoff = input
            .get("handoffPrompt")
            .map(|text| json!({"type":"text","text":text,"hidden":true}));
        user_content(&json!([prompt]))?;
        user_content(&json!(handoff.iter().chain([&prompt]).collect::<Vec<_>>()))?;
        // The desktop closes the chat this one replaces, so it may go one over.
        let slot = self.take_room(command, MAX_SESSIONS + 1).await?;
        let (mut start, title) = self.start_like(id).await?;
        start.model = text("modelId")?.or(start.model);
        start.effort = text("effortId")?.or(start.effort);
        start.mode = text("modeId")?.or(start.mode);

        let before = self.transcript(id, Some(item)).await?;
        let cut = before.last_message.filter(|_| !before.mid_turn);
        let native_id = match &cut {
            // The agent may have lost that message, for one after it compacted the conversation.
            Some(message) => self
                .copy_agent_session(id, Some(message))
                .await
                .unwrap_or_default(),
            None => None,
        };
        start.resume = native_id.map(|native_id| Resume {
            native_id,
            replaces: None,
            default_account: false,
        });
        let (chat, remembers) = self
            .open_branch(before.events, command, start, title, false, slot)
            .await?;

        let mut content = Vec::with_capacity(2);
        content.extend(handoff.filter(|_| !remembers));
        content.push(prompt);
        let mut sent =
            json!({"commandId":command,"clientId":format!("rewind-{command}"),"content":content});
        if let Some(snapshot) = input.get("snapshotWorktree") {
            sent["snapshotWorktree"] = snapshot.clone();
        }
        let session = string(&chat, "sessionId")?;
        if let Err(error) = self.live_command(session, "prompt", &sent).await {
            let _ = self.live_command(session, "closeSession", &json!({})).await;
            let command = command.to_owned();
            write(self.db.clone(), move |j| j.undo_create(&command)).await?;
            return Err(error);
        }
        Ok(chat)
    }

    /// Copies the running agent's conversation, up to and with `message` when one is named.
    /// `None` when the agent does not run or cannot do that.
    async fn copy_agent_session(&self, id: &str, message: Option<&str>) -> Result<Option<String>> {
        let live = self.sessions.lock().await.get(id).cloned();
        let Some(live) = live.filter(|live| !live.commands.is_closed()) else {
            return Ok(None);
        };
        let Some(forks) = live
            .forks
            .filter(|forks| message.is_none() || forks.at_message)
        else {
            return Ok(None);
        };
        let mut params = json!({"sessionId":live.native_id,"cwd":forks.cwd,"mcpServers":[]});
        if let Some(message) = message {
            params["_meta"] =
                json!({"jetbrains":{"air":{"fork":{"version":1,"messageId":message}}}});
        }
        let copy = live
            .agent
            .request("session/fork", params, TRANSLATED_START)
            .await?;
        Ok(copy["sessionId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned))
    }

    pub(super) async fn transcript(&self, id: &str, item: Option<String>) -> Result<Transcript> {
        let id = id.to_owned();
        write(self.db.clone(), move |j| {
            let session = j.session(&id)?.context("Native session not found")?;
            j.transcript(&session, item.as_deref(), now())
        })
        .await
    }

    /// The agent, account and settings of a chat, for one that carries it on, and its title.
    pub(super) async fn start_like(&self, id: &str) -> Result<(Start, Option<String>)> {
        let terminal_id = {
            let sessions = self.sessions.lock().await;
            sessions.get(id).and_then(|live| live.terminal.clone())
        };
        let id = id.to_owned();
        let (row, state) = write(self.db.clone(), move |j| {
            let session = j.session(&id)?.context("Native session not found")?;
            Ok((j.row(&session)?, j.session_state(&session)?))
        })
        .await?;
        let picked = |category: &str| {
            let option = select_option(&state, category)?;
            Some(option["currentValue"].as_str()?.to_owned())
        };
        let start = Start {
            harness: row.harness,
            workspace: row.scope_id,
            agent_config_id: row.agent_config_id,
            default_config: false,
            agent_profile_id: row.agent_profile_id,
            terminal_id,
            model: picked("model"),
            effort: picked("thought_level"),
            fast: picked("fast"),
            mode: state["modeId"].as_str().map(str::to_owned),
            remember: false,
            resume: None,
            account: state["account"].as_str().map(str::to_owned),
            pinned: state["pinned"] == true,
            home: state.get("home").cloned(),
            tried: Vec::new(),
            keep_replay: false,
        };
        Ok((start, row.title))
    }

    /// Starts the agent and a chat that begins with `history`. The flag says whether the agent
    /// remembers that history itself.
    async fn open_branch(
        &self,
        history: Vec<Value>,
        command: &str,
        start: Start,
        title: Option<String>,
        must_remember: bool,
        slot: Option<super::Slot>,
    ) -> Result<(Value, bool)> {
        let resuming = start.resume.is_some();
        let (acp, agent_id, mut launched) = self.launch(&start, resuming).await?;
        launched.slot = slot;
        let remembers = resuming && !launched.lost;
        ensure!(
            remembers || !must_remember,
            "The agent could not open its copy of this conversation"
        );
        let ready = (acp, agent_id, launched);
        let chat = self
            .open_chat(ready, history, command, start, title)
            .await?;
        Ok((chat, remembers))
    }

    /// Writes the chat of an agent that has started, beginning with `history`, and runs it.
    pub(super) async fn open_chat(
        &self,
        (acp, agent_id, mut launched): (AcpStdio, String, Launched),
        history: Vec<Value>,
        command: &str,
        start: Start,
        title: Option<String>,
    ) -> Result<Value> {
        if let Some(title) = title {
            launched.session["title"] = json!(title);
        }
        let workspace = start.workspace.clone();
        let (native_id, command) = (agent_id.clone(), command.to_owned());
        let (session, launched) = write(self.db.clone(), move |j| {
            j.create_ready(&command, now(), native_id, start, &launched, history)
                .map(|session| (session, launched))
        })
        .await?;
        let prompts = super::Prompts::default();
        Ok(self
            .go_live(session, acp, agent_id, workspace, launched, prompts)
            .await)
    }
}
