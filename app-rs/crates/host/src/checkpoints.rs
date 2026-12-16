//! Worktree snapshots around each turn of a chat this host runs, for the turn's changes card and
//! its Undo. host-service takes them (`createGitCheckpoints`), since only it knows which of its own
//! chats share the worktree; this sends it what `sessionCheckpoints` calls for a chat it runs.

use crate::bridge::Bridge;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

type Step = (Value, Option<oneshot::Sender<Option<String>>>);

/// One chat's steps, sent in order: a settled turn is recorded before the next snapshot is asked.
pub(crate) struct Checkpoints(Option<mpsc::UnboundedSender<Step>>);

impl Checkpoints {
    pub(crate) fn new(bridge: Option<Bridge>, session: String, workspace: String) -> Self {
        Self(bridge.map(|bridge| {
            let (send, mut steps) = mpsc::unbounded_channel::<Step>();
            tokio::spawn(async move {
                while let Some((step, reply)) = steps.recv().await {
                    let answer = bridge
                        .checkpoint(session.clone(), workspace.clone(), step)
                        .await;
                    if let Some(reply) = reply {
                        let _ = reply.send(answer.unwrap_or_default());
                    }
                }
            });
            send
        }))
    }

    /// The snapshot before a prompt, or `None` when the worktree could not be snapshotted in time.
    pub(crate) async fn capture(&self) -> Option<String> {
        self.ask(json!({"step":"capture"})).await
    }

    /// Sent for a turn without a snapshot as well: it may overlap another chat's.
    pub(crate) fn turn_started(&self, turn: &str, before: Option<String>) {
        self.send(json!({"step":"turnStarted","turnId":turn,"before":before}));
    }

    /// `snapshotted` waits until host-service knows: the desktop asks it for the turn's changes as
    /// soon as it sees the turn end. `anchor` finds the turn again after a resume.
    pub(crate) async fn turn_settled(&self, turn: &str, snapshotted: bool, anchor: Option<Value>) {
        let step = json!({"step":"turnSettled","turnId":turn,"anchor":anchor});
        if snapshotted {
            self.ask(step).await;
        } else {
            self.send(step);
        }
    }

    async fn ask(&self, step: Value) -> Option<String> {
        let (reply, answer) = oneshot::channel();
        self.0.as_ref()?.send((step, Some(reply))).ok()?;
        answer.await.ok()?
    }

    fn send(&self, step: Value) {
        if let Some(steps) = &self.0 {
            let _ = steps.send((step, None));
        }
    }
}
