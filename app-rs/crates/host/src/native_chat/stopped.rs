//! Chats whose agent stopped while they were still open: a message starts the agent again, and
//! what a restart cut off goes on when the owner says so (Node's `startStoppedAgent` and
//! `closedMidTurn`).

use super::{NativeChat, Start, Work, now, write};
use crate::bridge::Message;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// When the owner last chose to leave cut-off chats paused, beside `chat.db`.
const ANSWERED: &str = "rust-chats-kept-paused";
/// A host that never asked offers only what its own start cut off, not every old chat.
const FIRST_ASK: i64 = 60 * 60 * 1000;

/// `UNWATCHED_AGENT_STOP_MS`, and how often it is looked at.
const UNWATCHED: Duration = Duration::from_secs(10 * 60);
const SWEEP: Duration = Duration::from_secs(60);

/// An open chat whose last turn the host cut off.
pub(crate) struct CutOff {
    pub(crate) session: String,
    pub(crate) workspace: String,
    pub(crate) harness: String,
    pub(crate) title: Option<String>,
}

impl NativeChat {
    /// The running chat a message to `id` goes to. An open chat whose agent stopped gets it back
    /// on the same agent session, which makes a new chat; a later message to the old one follows
    /// it there. A closed chat stays closed.
    pub(crate) async fn wake(
        self: &Arc<Self>,
        id: &str,
        terminal: Option<String>,
    ) -> Result<String> {
        if self.live_ids().await.iter().any(|live| live == id) {
            return Ok(id.to_owned());
        }
        let lookup = id.to_owned();
        let row = write(self.db.clone(), move |journal| {
            let session = journal
                .session(&lookup)?
                .context("Chat session not found")?;
            let row = journal.row(&session)?;
            let Some(native_id) = row
                .harness_session_id
                .as_deref()
                .filter(|_| row.is_closed())
            else {
                return Ok(row);
            };
            let newest = journal.on_agent_session(&row.scope_id, &row.harness, native_id)?;
            Ok(newest.into_iter().next().unwrap_or(row))
        })
        .await?;
        ensure!(
            !row.is_closed(),
            "This chat is closed. Open it again before sending a message."
        );
        let native_id = row
            .harness_session_id
            .context("This chat has no saved agent session to open again")?;
        ensure!(
            self.serves(&json!(row.harness), true),
            "This chat's agent is not available here"
        );
        let mut start = json!({
            "harness":row.harness,"workspaceId":row.scope_id,
            "resume":{"harnessSessionId":native_id,"replacesSessionId":row.session_id}
        });
        if let Some(terminal) = terminal {
            start["terminalId"] = json!(terminal);
        }
        let start = Start::parse(&start).context("This chat could not be opened again")?;
        let command = crate::js::random_uuid().context("could not mint command ID")?;
        let Some(chat) = self.clone().create(command, start).await? else {
            bail!("This chat could not be opened again");
        };
        Ok(chat["sessionId"]
            .as_str()
            .context("This chat could not be opened again")?
            .to_owned())
    }

    /// A chat that was opened without its pane gets the pane's terminal when it shows up, so the
    /// sidebar follows it.
    pub(super) async fn adopt_terminal(&self, id: &str, terminal: Option<&str>) {
        let Some(terminal) = terminal else { return };
        let started = {
            let mut sessions = self.sessions.lock().await;
            let Some(live) = sessions.get_mut(id).filter(|live| live.terminal.is_none()) else {
                return;
            };
            live.terminal = Some(terminal.to_owned());
            live.started["terminalId"] = json!(terminal);
            live.started.clone()
        };
        if let Some(bridge) = &self.bridge
            && let Err(error) = bridge.publish(&[Message::Chat { event: started }]).await
        {
            eprintln!("[native-chat] {id} could not be shown in its pane's terminal: {error:#}");
        }
    }

    /// Stops the agents no pane has shown for a while (Node's `createUnwatchedAgentReaper`): each
    /// holds a few hundred MB. The chat stays open, and its pane or a message starts it again.
    pub(crate) async fn stop_unwatched_agents(self: Arc<Self>) {
        loop {
            tokio::time::sleep(SWEEP).await;
            let stopped = self.stop_unwatched(UNWATCHED).await;
            if stopped > 0 {
                println!("[native-chat] stopped {stopped} unwatched chat agent(s)");
            }
        }
    }

    /// One look at every running chat. Returns how many agents it stopped.
    pub(crate) async fn stop_unwatched(&self, after: Duration) -> usize {
        // The report to host-service listens too.
        let own = usize::from(self.bridge.is_some());
        let running: Vec<_> = {
            let sessions = self.sessions.lock().await;
            sessions
                .iter()
                .filter(|(_, live)| !live.commands.is_closed())
                .map(|(id, live)| {
                    let watched = live.events.receiver_count() > own;
                    (id.clone(), live.commands.clone(), watched)
                })
                .collect()
        };
        let mut unwatched = self.unwatched.lock().await;
        unwatched.retain(|id, _| running.iter().any(|(live, ..)| live == id));
        let mut stopped = 0;
        for (id, commands, watched) in running {
            let at = now();
            let since = *unwatched.get(&id).unwrap_or(&at);
            let stop = u128::from((at - since).unsigned_abs()) >= after.as_millis();
            let (reply, rests) = oneshot::channel();
            let asked = !watched && commands.try_send(Work::Rest { stop, reply }).is_ok();
            if !asked || !rests.await.unwrap_or(false) {
                unwatched.remove(&id);
            } else if stop {
                unwatched.remove(&id);
                stopped += 1;
            } else {
                unwatched.insert(id, since);
            }
        }
        stopped
    }

    /// The chats to offer at launch. A chat that went on since is not one of them.
    pub(crate) async fn cut_off(&self) -> Result<Vec<CutOff>> {
        let file = self.db.with_file_name(ANSWERED);
        let chats = write(self.db.clone(), move |journal| {
            let answered = std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| text.trim().parse().ok());
            let since = match answered {
                Some(at) => at,
                None => {
                    let at = now() - FIRST_ASK;
                    std::fs::write(&file, at.to_string())?;
                    at
                }
            };
            journal.cut_off(since)
        })
        .await?;
        Ok(chats
            .into_iter()
            .filter(|chat| self.serves(&json!(chat.harness), true))
            .collect())
    }

    pub(crate) async fn keep_cut_off_paused(&self) -> Result<()> {
        let file = self.db.with_file_name(ANSWERED);
        tokio::task::spawn_blocking(move || std::fs::write(file, now().to_string())).await??;
        Ok(())
    }

    /// Lets every cut-off chat go on, one after another and behind the answer, since each agent
    /// takes a while to start. One that fails stays cut off, for the next launch to offer.
    pub(crate) async fn resume_cut_off(self: Arc<Self>) -> Result<usize> {
        let mut continued = self.continued.clone().lock_owned().await;
        let mut chats = self.cut_off().await?;
        chats.retain(|chat| !continued.contains(&chat.session));
        let count = chats.len();
        tokio::spawn(async move {
            for chat in chats {
                match self.go_on_after(&chat.session).await {
                    Ok(id) => {
                        continued.insert(id);
                    }
                    Err(error) => eprintln!(
                        "[native-chat] {} could not go on after the restart: {error:#}",
                        chat.session
                    ),
                }
            }
        });
        Ok(count)
    }

    /// "Continue" first, then what waited behind the turn that was cut off. Returns the chat it
    /// goes on in.
    async fn go_on_after(self: &Arc<Self>, id: &str) -> Result<String> {
        let id = self.wake(id, None).await?;
        let command = || crate::js::random_uuid().context("could not mint command ID");
        let first = command()?;
        let prompt = json!({
            "commandId":first,"clientId":first,"snapshotWorktree":true,
            "content":[{"type":"text","text":crate::usage_limit::CONTINUE}]
        });
        let sent = self.command(&id, "prompt", &prompt).await?;
        if sent["queued"] == true {
            let next = json!({"commandId":command()?,"itemId":sent["itemId"]});
            self.command(&id, "steerQueuedPrompt", &next).await?;
        }
        Ok(id)
    }
}

/// The chats for the launch dialog, as Node's `ClosedMidTurnChat`.
pub(crate) fn offered(chats: Vec<CutOff>) -> Value {
    chats
        .into_iter()
        .map(|chat| json!({"sessionId":chat.session,"workspaceId":chat.workspace,"title":chat.title}))
        .collect()
}
