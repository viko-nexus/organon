//! The Rust host's way into what the original still owns (phase 13, wave 3-0): its event bus,
//! its git status cache and, since wave 3d, its workspace naming jobs. A Rust write that the
//! original would follow with `project:changed`, `workspace:changed` or a git status mark
//! sends the same message to `POST /front-door/bridge` on the original
//! (`front-door-bridge.ts`), after the write has committed. A branch checkout or rename asks it
//! to cancel the naming job first. It goes when host-service retires.

use anyhow::{Result, anyhow};
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;

use std::sync::{Arc, OnceLock, Weak};

use crate::procedures::git_status;
use crate::pull_request_runtime::Runtime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Created,
    Updated,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceChange {
    Created,
    Updated,
    /// What `archiveLocalWorkspace` runs after its write: the naming job is cancelled and
    /// stopped, and `workspace:changed` goes out as `deleted` (6-4e-3b).
    Deleted,
}

/// What holds a workspace that a destroy could not claim, and what a claim is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum WorkspaceBusy {
    Delete,
    Restore,
}

impl WorkspaceBusy {
    /// The CONFLICT message the original's destroy gives.
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Delete => "Deletion already in progress for this workspace",
            Self::Restore => "This workspace is being restored",
        }
    }
}

/// `RUST_DESTROY_CLAIM_MS` (workspace-cleanup.ts): a claim never released lapses then.
const DESTROY_CLAIM_HOLD: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The original's delete and restore guard (`claimWorkspaceDestroy`, `holdsWorkspaceDestroy`,
/// `releaseWorkspaceDestroy`), held in this host's memory with `ORGANON_NEXT_DESTROY_LOCK=1`
/// (phase 13 step 7-12). One claim per workspace; the same claim id and kind claimed again
/// starts its lapse over.
#[derive(Debug)]
pub(crate) struct WorkspaceLock {
    held: std::sync::Mutex<std::collections::HashMap<String, Held>>,
    hold: std::time::Duration,
}

#[derive(Debug)]
struct Held {
    claim: String,
    kind: WorkspaceBusy,
    until: std::time::Instant,
}

impl WorkspaceLock {
    pub(crate) fn new(hold: std::time::Duration) -> Self {
        Self {
            held: std::sync::Mutex::default(),
            hold,
        }
    }

    /// The claims that have not lapsed.
    fn live(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, Held>> {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = std::time::Instant::now();
        held.retain(|_, h| h.until > now);
        held
    }

    pub(crate) fn claim(
        &self,
        workspace_id: &str,
        claim: &str,
        kind: WorkspaceBusy,
    ) -> std::result::Result<(), WorkspaceBusy> {
        let mut held = self.live();
        if let Some(h) = held.get(workspace_id)
            && (h.claim != claim || h.kind != kind)
        {
            return Err(h.kind);
        }
        let until = std::time::Instant::now() + self.hold;
        let claim = claim.to_owned();
        held.insert(workspace_id.to_owned(), Held { claim, kind, until });
        Ok(())
    }

    pub(crate) fn holds(&self, workspace_id: &str, claim: &str) -> bool {
        self.live()
            .get(workspace_id)
            .is_some_and(|h| h.claim == claim)
    }

    pub(crate) fn release(&self, workspace_id: &str, claim: &str) -> bool {
        let mut held = self.live();
        if held.get(workspace_id).is_none_or(|h| h.claim != claim) {
            return false;
        }
        held.remove(workspace_id);
        true
    }
}

/// `/front-door/workspace-delete` on the original (front-door-bridge.ts).
const WORKSPACE_DELETE: &str = "/front-door/workspace-delete";

/// `/front-door/workspace-create` on the original (front-door-bridge.ts).
const WORKSPACE_CREATE: &str = "/front-door/workspace-create";

/// The original's `closeChats` waits for its chats to stop, which can take a while. When this
/// runs out, the original may still be closing them: the destroy goes on with a warning.
const CLOSE_CHATS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind")]
pub enum Message {
    #[serde(rename = "project")]
    Project {
        #[serde(rename = "projectId")]
        project_id: String,
        change: Change,
    },
    #[serde(rename = "workspace")]
    Workspace {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        change: WorkspaceChange,
    },
    #[serde(rename = "gitStatus")]
    GitStatus {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
    },
    /// The same, for the original's watch listeners as well: `git:changed` to every client, and
    /// the workspace's pull request row. Without `paths`, any file may have changed.
    #[serde(rename = "gitChanged")]
    GitChanged {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        paths: Option<Vec<String>>,
    },
    /// `cancelAndWaitWorkspaceTitleCommit`: the naming job is cancelled, and a branch rename it
    /// is committing has finished, when the bridge answers. Sent before a branch checkout or
    /// rename (wave 3d), once, with `CANCEL_NAMING_TIMEOUT`.
    #[serde(rename = "cancelNaming")]
    CancelNaming {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
    },
    /// What `updateLocalWorkspace` runs for a branch the user chose: the naming job is
    /// cancelled, and naming may still retitle the workspace, never rename its branch.
    #[serde(rename = "branchChosen")]
    BranchChosen {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
    },
    /// What `updateLocalWorkspace` runs for a name the user typed: the naming job is cancelled
    /// and naming stops for good (wave 4-2).
    #[serde(rename = "nameChosen")]
    NameChosen {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
    },
    /// A tag folder scope written: `tag-folders:changed` with what `user_id` sees (wave 4).
    #[serde(rename = "tagFolders")]
    TagFolders {
        scope: String,
        #[serde(rename = "userId")]
        user_id: Option<String>,
    },
    /// A terminal agent's hook, for what the original runs after one: `agent:lifecycle`, the
    /// workspace's activity and naming, and the linked task's start (`fanOutAgentLifecycle`).
    #[serde(rename = "agentLifecycle")]
    AgentLifecycle { event: serde_json::Value },
    /// `agent:bindings-changed`.
    #[serde(rename = "agentBindingsChanged")]
    AgentBindingsChanged {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        #[serde(rename = "occurredAt")]
        occurred_at: i64,
    },
    /// The workspace's live terminal agents as this host's store holds them, for the original's
    /// readers of its own store (a send to an agent) until they move (6-4d-4b).
    #[serde(rename = "agentBindings")]
    AgentBindings {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        bindings: Vec<serde_json::Value>,
    },
    /// What a create runs for a workspace it names by AI (`setWorkspaceNamingState`, then
    /// `scheduleWorkspaceNaming`). Sent again while its naming is still owed, it starts nothing.
    #[serde(rename = "startNaming")]
    StartNaming {
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        prompt: String,
        /// The generated branch naming may still rename; `None` keeps the branch.
        branch: Option<String>,
        agent: Option<String>,
    },
    /// `workspace:create-settled` for an enqueued create: what the original's `createEnqueued`
    /// sends after its `create`. The same event sent again goes out once.
    #[serde(rename = "createSettled")]
    CreateSettled { event: serde_json::Value },
    /// `terminal:lifecycle`.
    #[serde(rename = "terminalLifecycle")]
    TerminalLifecycle { event: serde_json::Value },
    /// `port:changed`, labelled by the original.
    #[serde(rename = "portChanged")]
    PortChanged {
        #[serde(rename = "eventType")]
        event_type: String,
        port: serde_json::Value,
        /// The label this host gives an added port, for the clients it tells itself (6-4e-5b).
        /// Not sent: the original labels the port it is told of.
        #[serde(skip)]
        label: Option<String>,
    },
    /// What the sidebar now shows of a chat this host runs (`chat_report.rs`).
    #[serde(rename = "chat")]
    Chat { event: serde_json::Value },
    /// A turn this host runs, which may overlap one of the original's (`checkpoints.rs`).
    #[serde(rename = "checkpoint")]
    Checkpoint {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "workspaceId")]
        workspace_id: String,
        checkpoint: serde_json::Value,
    },
}

/// The original answers a bridge call from memory; a stuck one must not hold the procedure.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The most messages the bridge takes in one request (`bodySchema`, front-door-bridge.ts).
const MAX_MESSAGES: usize = 100;

/// How long a terminal call waits for the layer to start.
const LAYER_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(300)
} else {
    std::time::Duration::from_secs(20)
};

/// A naming job's commit renames the branch in the worker pool with a 10 second limit
/// (`GIT_TASK_TIMEOUT_MS`, workspace-naming-job.ts); the wait for it gets that and more.
pub const CANCEL_NAMING_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Clone)]
pub struct Bridge {
    url: String,
    secret: String,
    client: reqwest::Client,
    /// Hears what the original's pull request runtime heard from its watcher and event bus.
    pull_requests: Arc<OnceLock<Weak<Runtime>>>,
    /// The terminal layer, when this host runs it (`ORGANON_NEXT_TERMINALS`).
    terminals: Arc<OnceLock<Weak<crate::terminal_layer::TerminalLayer>>>,
    /// The layer is starting: its calls wait for it instead of going to the original, which
    /// has handed its terminals to this host (6-4d-4b-2b).
    terminals_expected: Arc<std::sync::atomic::AtomicBool>,
    /// The chats this host runs, when it runs any: a destroy closes the workspace's.
    native_chat: Arc<OnceLock<Weak<crate::native_chat::NativeChat>>>,
    /// With `ORGANON_NEXT_EVENTS=1`, the `/events` clients' queue: what the original would
    /// broadcast for a message goes there from here, and the original only runs its listeners.
    events: Option<tokio::sync::broadcast::Sender<axum::extract::ws::Utf8Bytes>>,
    /// The database the snapshots for those clients are read from (6-4e-5c).
    db_path: Option<std::path::PathBuf>,
    /// With `ORGANON_NEXT_DESTROY_LOCK=1`, the delete and restore guard is held here, not in the
    /// original (7-12).
    lock: Option<Arc<WorkspaceLock>>,
    /// With `ORGANON_NEXT_ACTIVITY=1`, the database where a lifecycle event sent from here
    /// stamps its workspace's activity, before the original hears of it (7-11a).
    activity: Option<std::path::PathBuf>,
    /// With `ORGANON_NEXT_CHAT_BINDINGS=1`, a chat this host runs is written into its own
    /// terminal layer as it is sent, not copied back by the original (7-11b).
    chat_bindings: bool,
    /// With `ORGANON_NEXT_SESSION_ACCOUNT=1` too, `os.homedir()` and the usage reads' environment,
    /// with which a shown chat's account is captured here (7-11c-3).
    accounts: Option<(String, crate::procedures::UsageEnv)>,
    /// The naming job, when this host runs it (`ORGANON_NEXT_NAMING`, 7-10a).
    naming: Arc<OnceLock<Weak<crate::procedures::workspace_naming::Naming>>>,
    /// With `ORGANON_NEXT_HOST_ONLY=1` no original runs: nothing is posted to it (7-8c-2).
    host_only: bool,
    /// With `ORGANON_NEXT_NODE_CHATLESS=1` the original runs no chats (7-r4).
    node_chatless: bool,
}

/// The secret stays out of logs and panics.
impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge").field("url", &self.url).finish()
    }
}

impl Bridge {
    pub fn new(upstream: &str, secret: String, client: reqwest::Client) -> Self {
        Self {
            url: format!("{}/front-door/bridge", upstream.trim_end_matches('/')),
            secret,
            client,
            pull_requests: Arc::default(),
            terminals: Arc::default(),
            terminals_expected: Arc::default(),
            native_chat: Arc::default(),
            events: None,
            db_path: None,
            lock: None,
            activity: None,
            chat_bindings: false,
            accounts: None,
            naming: Arc::default(),
            host_only: false,
            node_chatless: false,
        }
    }

    /// The original runs no chats (7-r4): a row it left running is stale.
    pub fn node_chatless(mut self) -> Self {
        self.node_chatless = true;
        self
    }

    /// Whether the original runs chats of its own, which a turn here may overlap.
    pub(crate) fn runs_chats(&self) -> bool {
        !self.host_only && !self.node_chatless
    }

    /// No original runs (7-8c-2): the clients are told here, and nothing is posted to it.
    pub fn host_only(mut self) -> Self {
        self.host_only = true;
        self
    }

    /// From now on the naming messages are run by `naming`.
    pub(crate) fn hand_naming_to(&self, naming: &Arc<crate::procedures::workspace_naming::Naming>) {
        let _ = self.naming.set(Arc::downgrade(naming));
    }

    /// From now on the delete and restore guard is held here (7-12).
    pub fn with_workspace_lock(mut self) -> Self {
        self.lock = Some(Arc::new(WorkspaceLock::new(DESTROY_CLAIM_HOLD)));
        self
    }

    /// The guard, when this host holds it.
    pub(crate) fn workspace_lock(&self) -> Option<&Arc<WorkspaceLock>> {
        self.lock.as_ref()
    }

    /// From now on what the original's `showChat` writes for a chat this host runs goes into
    /// this host's terminal layer here, and the original keeps only its own copy (7-11b).
    pub fn with_chat_bindings(mut self) -> Self {
        self.chat_bindings = true;
        self
    }

    /// From now on a chat shown here gets the account of its login here, which the original then
    /// takes from the message instead of capturing it (7-11c-3). Only with [`Self::with_chat_bindings`].
    pub(crate) fn with_session_accounts(
        mut self,
        home: String,
        env: crate::procedures::UsageEnv,
    ) -> Self {
        self.accounts = Some((home, env));
        self
    }

    /// From now on a lifecycle event sent from here stamps its workspace's `lastActivityAt`
    /// first, as `touchLocalWorkspaceActivity` does, and the original's fan-out skips it (7-11a).
    pub fn with_activity(mut self, db_path: Option<std::path::PathBuf>) -> Self {
        self.activity = db_path;
        self
    }

    /// From now on this host tells the `/events` clients itself of what it sends (6-4e-5b).
    pub fn with_events(
        mut self,
        events: tokio::sync::broadcast::Sender<axum::extract::ws::Utf8Bytes>,
        db_path: Option<std::path::PathBuf>,
    ) -> Self {
        self.events = Some(events);
        self.db_path = db_path;
        self
    }

    /// Whether this host tells the clients itself, so a port's label is wanted here.
    pub(crate) fn tells_clients(&self) -> bool {
        self.events.is_some()
    }

    pub(crate) fn hand_native_chat_to(&self, native: &Arc<crate::native_chat::NativeChat>) {
        let _ = self.native_chat.set(Arc::downgrade(native));
    }

    pub(crate) fn native_chat(&self) -> Option<Arc<crate::native_chat::NativeChat>> {
        self.native_chat.get().and_then(Weak::upgrade)
    }

    pub fn hand_terminals_to(&self, layer: &Arc<crate::terminal_layer::TerminalLayer>) {
        let _ = self.terminals.set(Arc::downgrade(layer));
    }

    pub fn terminals(&self) -> Option<Arc<crate::terminal_layer::TerminalLayer>> {
        self.terminals.get().and_then(Weak::upgrade)
    }

    pub fn expect_terminals(&self, expected: bool) {
        self.terminals_expected
            .store(expected, std::sync::atomic::Ordering::Relaxed);
    }

    /// The layer, waiting up to `LAYER_WAIT` while it starts. `None` when this host does not
    /// run terminals, or the layer did not come up in time.
    pub async fn terminals_ready(&self) -> Option<Arc<crate::terminal_layer::TerminalLayer>> {
        let deadline = tokio::time::Instant::now() + LAYER_WAIT;
        loop {
            if let Some(layer) = self.terminals() {
                return Some(layer);
            }
            let expected = self
                .terminals_expected
                .load(std::sync::atomic::Ordering::Relaxed);
            if !expected || tokio::time::Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    pub fn terminals_expected(&self) -> bool {
        self.terminals_expected
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// From now on a changed or created workspace is synced by `runtime`.
    pub fn hand_pull_requests_to(&self, runtime: &Arc<Runtime>) {
        let _ = self.pull_requests.set(Arc::downgrade(runtime));
    }

    pub fn pull_requests(&self) -> Option<Arc<Runtime>> {
        self.pull_requests.get().and_then(Weak::upgrade)
    }

    fn tell_pull_requests(&self, messages: &[Message]) {
        let Some(runtime) = self.pull_requests() else {
            return;
        };
        for message in messages {
            match message {
                Message::GitChanged { workspace_id, .. } => runtime.changed(workspace_id),
                Message::Workspace {
                    workspace_id,
                    change: WorkspaceChange::Created,
                } => runtime.created(workspace_id),
                _ => {}
            }
        }
    }

    /// Sends the messages after the write has committed. A failed connection or a 5xx is tried
    /// once more, since a lost event leaves the UI showing the old state; a refusal (4xx) is
    /// not, as it would be refused again.
    pub async fn publish(&self, messages: &[Message]) -> Result<()> {
        self.send(messages, TIMEOUT, 2).await
    }

    /// One try, with `timeout`: for a message the original may take long to answer, where a
    /// second try would only wait on the same work again.
    pub async fn publish_once(
        &self,
        messages: &[Message],
        timeout: std::time::Duration,
    ) -> Result<()> {
        self.send(messages, timeout, 1).await
    }

    /// The chats the original runs. `None` when it does not say.
    pub(crate) async fn live_chats(&self) -> Option<crate::chat_reads::LiveSessions> {
        // With no original, or none of its chats, none runs: a row it left running is stale.
        if self.host_only || self.node_chatless {
            return Some(crate::chat_reads::LiveSessions::new());
        }
        let upstream = self.url.trim_end_matches("/front-door/bridge");
        live_chats(&self.client, upstream, &self.secret).await
    }

    /// One of the original's own tRPC calls, sent once. Returns the call's data.
    pub(crate) async fn call(
        &self,
        path: &str,
        input: &serde_json::Value,
        timeout: std::time::Duration,
    ) -> Result<serde_json::Value> {
        self.call_as(path, input, timeout, &[]).await
    }

    /// [`Self::call`] with the client's own headers, such as `x-organon-user-id`.
    pub(crate) async fn call_as(
        &self,
        path: &str,
        input: &serde_json::Value,
        timeout: std::time::Duration,
        headers: &[(&str, &str)],
    ) -> Result<serde_json::Value> {
        if self.host_only {
            return Err(anyhow!(crate::front_door::NO_ORIGINAL));
        }
        if self.node_chatless && path.starts_with("/chat-v3/") {
            return Err(anyhow!("The original runs no chats"));
        }
        let upstream = self.url.trim_end_matches("/front-door/bridge");
        let mut request = self
            .client
            .post(format!("{upstream}{path}"))
            .bearer_auth(&self.secret)
            .header(CONTENT_TYPE, "application/json");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = request
            .timeout(timeout)
            .body(input.to_string())
            .send()
            .await?;
        let status = response.status();
        let mut answer: serde_json::Value = serde_json::from_slice(&response.bytes().await?)
            .map_err(|_| anyhow!("{path} answered {status}"))?;
        if !status.is_success() {
            let error = &answer["error"];
            let message = [&error["message"], &error["json"]["message"]];
            let message = message.iter().find_map(|text| text.as_str());
            return Err(anyhow!("{path}: {}", message.unwrap_or(status.as_str())));
        }
        Ok(answer["result"]["data"].take())
    }

    /// Claims the workspace for a destroy with the original's own delete and restore guard.
    /// The caller makes `claim`, a new id per destroy, and may send the same claim again when an
    /// answer was lost: the original claims it again and starts its lapse over. A claim lapses
    /// after ten minutes (`RUST_DESTROY_CLAIM_MS`), so a destroy must finish within that.
    ///
    /// The guard lives in the original's memory. When host-service restarts, the claim is gone
    /// and its startup reconciler may finish or undo the delete; `check_destroy` then answers
    /// false. A false from `check_destroy` or `release_destroy` means the other side may have
    /// acted on the workspace.
    pub(crate) async fn claim_destroy(
        &self,
        workspace_id: &str,
        claim: &str,
    ) -> Result<std::result::Result<(), WorkspaceBusy>> {
        if let Some(lock) = &self.lock {
            return Ok(lock.claim(workspace_id, claim, WorkspaceBusy::Delete));
        }
        let input = serde_json::json!({
            "action": "claim", "workspaceId": workspace_id, "claim": claim,
        });
        self.claim_workspace(input).await
    }

    /// [`Bridge::claim_destroy`] for a restore (6-4e-6a): the original holds it as its own
    /// restore, so its deletes and restores refuse while it holds. `check_destroy` and
    /// `release_destroy` work on it the same way.
    pub(crate) async fn claim_restore(
        &self,
        workspace_id: &str,
        claim: &str,
    ) -> Result<std::result::Result<(), WorkspaceBusy>> {
        if let Some(lock) = &self.lock {
            return Ok(lock.claim(workspace_id, claim, WorkspaceBusy::Restore));
        }
        let input = serde_json::json!({
            "action": "claim", "workspaceId": workspace_id, "claim": claim, "kind": "restore",
        });
        self.claim_workspace(input).await
    }

    async fn claim_workspace(
        &self,
        input: serde_json::Value,
    ) -> Result<std::result::Result<(), WorkspaceBusy>> {
        let mut answer = self.call(WORKSPACE_DELETE, &input, TIMEOUT).await?;
        if answer["claimed"] == true {
            return Ok(Ok(()));
        }
        Ok(Err(serde_json::from_value(answer["busy"].take())?))
    }

    /// Whether `claim` still holds the workspace: checked before each step that cannot be undone.
    pub(crate) async fn check_destroy(&self, workspace_id: &str, claim: &str) -> Result<bool> {
        if let Some(lock) = &self.lock {
            return Ok(lock.holds(workspace_id, claim));
        }
        let input = serde_json::json!({
            "action": "check", "workspaceId": workspace_id, "claim": claim,
        });
        let answer = self.call(WORKSPACE_DELETE, &input, TIMEOUT).await?;
        Ok(answer["held"] == true)
    }

    /// Releases a claim from `claim_destroy`. False when it had lapsed or the original restarted.
    pub(crate) async fn release_destroy(&self, workspace_id: &str, claim: &str) -> Result<bool> {
        if let Some(lock) = &self.lock {
            return Ok(lock.release(workspace_id, claim));
        }
        let input = serde_json::json!({
            "action": "release", "workspaceId": workspace_id, "claim": claim,
        });
        let answer = self.call(WORKSPACE_DELETE, &input, TIMEOUT).await?;
        Ok(answer["released"] == true)
    }

    /// The original's `closeChats`: its own chats in the workspace, and the chats of this host
    /// that its sidebar shows in a terminal there. The error is the original's message. A timeout
    /// (`CLOSE_CHATS_TIMEOUT`) is an error too, while the original may still be closing them.
    pub(crate) async fn close_chats(&self, workspace_id: &str) -> Result<()> {
        let input = serde_json::json!({ "action": "closeChats", "workspaceId": workspace_id });
        let answer = self
            .call(WORKSPACE_DELETE, &input, CLOSE_CHATS_TIMEOUT)
            .await?;
        match &answer["error"] {
            serde_json::Value::Null if answer.get("error").is_some() => Ok(()),
            serde_json::Value::String(message) => Err(anyhow!("{message}")),
            _ => Err(anyhow!("closeChats gave no answer: {answer}")),
        }
    }

    /// The first agents a create asks for, run by the original as its `create` runs them
    /// (`dispatchSugarAgents`): a chat starts in its chat runtime. One result per launch, in order,
    /// each `{ ok: true, kind, sessionId, label, ... }` or `{ ok: false, error }`. The caller
    /// makes `launch_id`, one per create, and may send the same call again when an answer was
    /// lost: the original answers what it launched the first time.
    pub(crate) async fn launch_agents(
        &self,
        workspace_id: &str,
        launch_id: &str,
        launches: &[serde_json::Value],
        timeout: std::time::Duration,
    ) -> Result<Vec<serde_json::Value>> {
        let input = serde_json::json!({
            "action": "launchAgents",
            "workspaceId": workspace_id,
            "launchId": launch_id,
            "launches": launches,
        });
        let mut answer = self.call(WORKSPACE_CREATE, &input, timeout).await?;
        match answer["agents"].take() {
            serde_json::Value::Array(agents) if agents.len() == launches.len() => Ok(agents),
            other => Err(anyhow!("launchAgents gave no answer: {other}")),
        }
    }

    async fn send(
        &self,
        messages: &[Message],
        timeout: std::time::Duration,
        tries: usize,
    ) -> Result<()> {
        let named;
        let messages = match self.naming.get().and_then(Weak::upgrade) {
            Some(naming) => {
                named = naming.apply(messages).await;
                named.as_slice()
            }
            None => messages,
        };
        if messages.is_empty() {
            return Ok(());
        }
        let touched;
        let messages = match &self.activity {
            Some(db) => {
                touched = touch_activity(db.clone(), messages).await;
                touched.as_slice()
            }
            None => messages,
        };
        let shown;
        let messages = match self.terminals().filter(|_| self.chat_bindings) {
            Some(layer) => {
                shown =
                    show_chats(&layer.store, &layer.ports, self.accounts.clone(), messages).await;
                shown.as_slice()
            }
            None => messages,
        };
        // Chunked after the stamps, whose `updated` changes would push a full batch past the
        // bridge's limit, which refuses it whole.
        for batch in messages.chunks(MAX_MESSAGES) {
            self.post(batch, timeout, tries).await?;
        }
        Ok(())
    }

    async fn post(
        &self,
        messages: &[Message],
        timeout: std::time::Duration,
        tries: usize,
    ) -> Result<()> {
        self.tell_pull_requests(messages);
        // Before anyone is told: who asks next must not get the old status from this host. The git
        // watcher records what it sees itself.
        for message in messages {
            if let Message::GitStatus { workspace_id } = message {
                git_status::record(workspace_id, None);
            }
        }
        let mut body = serde_json::json!({ "messages": messages });
        // In the order sent, before the original hears: it may be slow, and is told not to.
        // A batch this host cannot tell in full is left to the original, whole.
        if let Some(events) = &self.events
            && let Some(told) = client_events(messages, self.db_path.clone()).await
        {
            for event in told {
                // No client connected is not a failure: the original drops the event too.
                let _ = events.send(event.to_string().into());
            }
            body["published"] = serde_json::Value::Bool(true);
        }
        if self.host_only {
            let here = RunHere {
                naming: self.naming.get().and_then(Weak::upgrade).is_some(),
                activity: self.activity.is_some(),
                chats: self.chat_bindings && self.terminals().is_some(),
            };
            if let Some(kind) = messages
                .iter()
                .find_map(|message| original_only(message, here))
            {
                return Err(anyhow!("no original to run the {kind} message"));
            }
            if body["published"] == serde_json::Value::Bool(true)
                && let Some(events) = &self.events
            {
                for event in messages.iter().flat_map(shown_chat_events) {
                    let _ = events.send(event.to_string().into());
                }
            }
            return match body["published"] {
                serde_json::Value::Bool(true) => Ok(()),
                _ => Err(anyhow!(
                    "no original to tell, and the clients were not told here"
                )),
            };
        }
        let body = serde_json::to_vec(&body)?;
        let mut last = anyhow!("the bridge was not reached");
        for _ in 0..tries {
            let sent = self
                .client
                .post(&self.url)
                .bearer_auth(&self.secret)
                .header(CONTENT_TYPE, "application/json")
                .timeout(timeout)
                .body(body.clone())
                .send()
                .await;
            match sent {
                Ok(response) if response.status().is_success() => {
                    return Ok(());
                }
                Ok(response) if response.status().is_client_error() => {
                    return Err(anyhow!(
                        "the bridge refused the messages: {}",
                        response.status()
                    ));
                }
                Ok(response) => last = anyhow!("the bridge answered {}", response.status()),
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }
}

/// [`show_chat`] for each chat in `messages`. With `accounts`, a chat that takes its terminal
/// with a login gets its account here, and the message carries it as `terminal.account` (null for
/// no login) so the original's `showChat` does not capture it again. A login the port does not
/// model is left to the original, which captures it as before.
async fn show_chats(
    store: &crate::terminal_agents::Store,
    ports: &crate::ports::Ports,
    accounts: Option<(String, crate::procedures::UsageEnv)>,
    messages: &[Message],
) -> Vec<Message> {
    let mut out = Vec::with_capacity(messages.len());
    for message in messages {
        let Message::Chat { event } = message else {
            out.push(message.clone());
            continue;
        };
        let account = match &accounts {
            Some((home, env)) => chat_account(store, event, home, env).await,
            None => None,
        };
        show_chat(store, ports, event, account.clone().flatten());
        let mut event = event.clone();
        if let Some(account) = account {
            event["terminal"]["account"] = account.unwrap_or(serde_json::Value::Null);
        }
        out.push(Message::Chat { event });
    }
    out
}

/// `showChat`'s `captureSessionAccount`, for a chat that takes its terminal with a login.
/// `None` when nothing is to be captured, or the port leaves it to the original.
async fn chat_account(
    store: &crate::terminal_agents::Store,
    event: &serde_json::Value,
    home: &str,
    env: &crate::procedures::UsageEnv,
) -> Option<Option<serde_json::Value>> {
    let terminal = &event["terminal"];
    let login = terminal["login"].as_object()?;
    let session = terminal["chat"]["sessionId"].as_str()?;
    let shown = store
        .get_chat(terminal["id"].as_str()?)
        .and_then(|b| b.chat_session_id);
    if shown.as_deref() == Some(session) {
        return None;
    }
    let agent = login.get("agent")?.as_str()?.to_owned();
    let profile = login.get("profile")?.as_str()?.to_owned();
    let api_key = login.get("apiKey")?.as_bool()?;
    let (home, env) = (home.to_owned(), env.clone());
    tokio::task::spawn_blocking(move || {
        crate::procedures::capture_session_account(Some(&agent), &profile, api_key, &home, &env)
    })
    .await
    .ok()
    .flatten()
}

/// The writes the original's `showChat` made into this host's layer through its terminal calls
/// (`recordEvent`, `updateChat`, `endChat`, `portsChat`, `portsUpsert`, `portsUnregister`), for
/// the chat a terminal now shows. shortcut: the original skips them while one of its own chats
/// holds the terminal (`rustChat`); this host does not know its chats, so its copy can show the
/// Rust chat there first. Goes away with Antigravity's move to this host (phase 20).
fn show_chat(
    store: &crate::terminal_agents::Store,
    ports: &crate::ports::Ports,
    event: &serde_json::Value,
    account: Option<serde_json::Value>,
) {
    let terminal = &event["terminal"];
    let (Some(workspace), Some(id)) = (event["workspaceId"].as_str(), terminal["id"].as_str())
    else {
        return;
    };
    let chat = &terminal["chat"];
    if !chat.is_object() {
        ports.unregister_session(id);
        store.end_chat(id);
        return;
    }
    ports.set_chat_terminal(id, true);
    let pid = chat["pid"].as_i64().and_then(|pid| i32::try_from(pid).ok());
    ports.upsert_session(id, workspace, pid);
    let (Some(session), Some(at)) = (chat["sessionId"].as_str(), chat["at"].as_i64()) else {
        return;
    };
    let text = |key: &str| chat[key].as_str().map(str::to_owned);
    let event = crate::terminal_agents::Event {
        launch_id: None,
        account,
        terminal_id: id.to_owned(),
        workspace_id: workspace.to_owned(),
        event_type: text("eventType").unwrap_or_default(),
        agent_id: text("agentId"),
        agent_session_id: text("agentSessionId"),
        definition_id: None,
        occurred_at: at,
    };
    store.record_chat_event(event, session);
    let tasks = chat["backgroundTasks"].as_array().cloned();
    store.update_chat(id, None, tasks, chat["queuedPrompts"].as_i64());
}

/// `WORKSPACE_ACTIVITY_THROTTLE_MS`: one stamp per burst of hooks.
const ACTIVITY_THROTTLE_MS: i64 = 30_000;

/// The workspace and time of a lifecycle event in `message`, the ones the original's
/// `fanOutAgentLifecycle` runs for: a terminal agent's hook, or a chat whose terminal shows it
/// with a lifecycle event (`showChat`).
fn lifecycle_of(message: &Message) -> Option<(&str, i64)> {
    let (workspace, at) = match message {
        Message::AgentLifecycle { event } => (&event["workspaceId"], &event["occurredAt"]),
        Message::Chat { event } => {
            let terminal = &event["terminal"];
            if !terminal["lifecycle"].is_object() || !terminal["chat"].is_object() {
                return None;
            }
            (&event["workspaceId"], &terminal["chat"]["at"])
        }
        _ => return None,
    };
    Some((workspace.as_str()?, at.as_i64()?))
}

/// `touchLocalWorkspaceActivity` for each lifecycle event in `messages`: a live workspace not
/// stamped in the last 30 seconds gets `lastActivityAt` set to the event's time, and an
/// `updated` change right after the event, as the original broadcasts the row after its write.
/// Best effort: a failed write leaves the messages as they are, as the original only logs it.
async fn touch_activity(db: std::path::PathBuf, messages: &[Message]) -> Vec<Message> {
    let wanted: Vec<(String, i64)> = messages
        .iter()
        .filter_map(lifecycle_of)
        .map(|(w, at)| (w.to_owned(), at))
        .collect();
    if wanted.is_empty() {
        return messages.to_vec();
    }
    let stamped = crate::procedures::write_db_at(Some(db), move |tx| {
        wanted
            .iter()
            .map(|(workspace, at)| stamp_activity(tx, workspace, *at))
            .collect::<rusqlite::Result<Vec<bool>>>()
    })
    .await;
    let Some(mut stamped) = stamped.map(Vec::into_iter) else {
        eprintln!("[agent-lifecycle] failed to record activity");
        return messages.to_vec();
    };
    let mut out = Vec::with_capacity(messages.len() + 1);
    for message in messages {
        out.push(message.clone());
        if let Some((workspace, _)) = lifecycle_of(message)
            && stamped.next() == Some(true)
        {
            out.push(Message::Workspace {
                workspace_id: workspace.to_owned(),
                change: WorkspaceChange::Updated,
            });
        }
    }
    out
}

/// One stamp: whether it wrote.
fn stamp_activity(
    tx: &rusqlite::Transaction<'_>,
    workspace: &str,
    at: i64,
) -> rusqlite::Result<bool> {
    use rusqlite::OptionalExtension;
    let row: Option<(Option<i64>, Option<i64>)> = tx
        .query_row(
            "SELECT archived_at, last_activity_at FROM workspaces WHERE id = ?1",
            [workspace],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((None, last)) if last.is_none_or(|last| at - last >= ACTIVITY_THROTTLE_MS) => {
            tx.execute(
                "UPDATE workspaces SET last_activity_at = ?1 WHERE id = ?2",
                rusqlite::params![at, workspace],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Copies `keys` of `value` that are there, in that order: what zod's object parse keeps.
fn pick(value: &serde_json::Value, keys: &[&str]) -> serde_json::Map<String, serde_json::Value> {
    keys.iter()
        .filter_map(|&key| Some((key.to_owned(), value.get(key)?.clone())))
        .collect()
}

/// `{type, ...fields}`, as the original's `broadcast` builds it.
fn typed(kind: &str, fields: serde_json::Map<String, serde_json::Value>) -> serde_json::Value {
    let mut event = serde_json::Map::new();
    event.insert("type".into(), kind.into());
    event.extend(fields);
    serde_json::Value::Object(event)
}

/// [`client_event`] for each message, in order; `None` when one cannot be told here: the
/// database is not there, a read failed, or a row holds what is not reproduced.
async fn client_events(
    messages: &[Message],
    db_path: Option<std::path::PathBuf>,
) -> Option<Vec<serde_json::Value>> {
    let reads = messages.iter().any(reads_rows);
    let messages = messages.to_vec();
    let tell = move |conn: Option<&rusqlite::Connection>| {
        messages
            .iter()
            .filter_map(|m| client_event(m, conn).transpose())
            .collect::<rusqlite::Result<Vec<_>>>()
    };
    if !reads {
        return tell(None).ok();
    }
    crate::procedures::read_db_at(db_path, move |conn| tell(Some(conn))).await
}

/// `project:changed`, `workspace:changed` and `tag-folders:changed` as the original's bridge
/// sends them, from the rows it reads; `None` where it sends nothing (a row it does not find).
fn snapshot_event(
    message: &Message,
    conn: &rusqlite::Connection,
) -> rusqlite::Result<Option<serde_json::Value>> {
    use crate::procedures::snapshots;
    use serde_json::json;
    let now = crate::terminal::now();
    Ok(match message {
        Message::Project {
            project_id,
            change: Change::Deleted,
        } => Some(json!({
            "type": "project:changed", "projectId": project_id, "eventType": "deleted",
            "project": null, "occurredAt": now,
        })),
        Message::Project { project_id, change } => {
            snapshots::project(conn, project_id)?.map(|project| {
                json!({
                    "type": "project:changed", "projectId": project_id, "eventType": change,
                    "project": project, "occurredAt": now,
                })
            })
        }
        Message::Workspace {
            workspace_id,
            change,
        } => match (change, snapshots::workspace(conn, workspace_id)?) {
            // A live row was not archived: the original drops it from no list.
            (WorkspaceChange::Deleted, Some((_, false))) => None,
            (WorkspaceChange::Deleted, _) => Some(json!({
                "type": "workspace:changed", "workspaceId": workspace_id, "eventType": "deleted",
                "workspace": null, "occurredAt": now,
            })),
            (_, None) => None,
            (change, Some((workspace, _))) => Some(json!({
                "type": "workspace:changed", "workspaceId": workspace_id, "eventType": change,
                "workspace": workspace, "occurredAt": now,
            })),
        },
        Message::TagFolders { scope, user_id } => Some(json!({
            "type": "tag-folders:changed",
            "scope": scope,
            "settings": snapshots::tag_folders(conn, scope, user_id.as_deref())?,
            "occurredAt": now,
        })),
        _ => None,
    })
}

/// What the original's event bus sends every client after the bridge applies `message`, with
/// the fields its bridge schema keeps, in the schema's order (6-4e-5b). `occurredAt` is now when
/// the original stamps it on receipt. `Ok(None)` for a message it sends no client; the rows a
/// snapshot needs come from `conn`.
fn client_event(
    message: &Message,
    conn: Option<&rusqlite::Connection>,
) -> rusqlite::Result<Option<serde_json::Value>> {
    match conn {
        Some(conn) if reads_rows(message) => snapshot_event(message, conn),
        _ => Ok(plain_event(message)),
    }
}

/// What this host runs itself of what the original runs for a bridge message.
#[derive(Clone, Copy)]
struct RunHere {
    /// The naming job (`ORGANON_NEXT_NAMING`).
    naming: bool,
    /// The workspace activity stamp (`ORGANON_NEXT_ACTIVITY`).
    activity: bool,
    /// The chat a terminal shows, in its own layer (`ORGANON_NEXT_CHAT_BINDINGS`).
    chats: bool,
}

/// The kind of a message that only the original acts on, which is lost with no original
/// (7-8c-2, 7-8c-0). Not one: a `checkpoint`, since this host takes and settles its turns'
/// snapshots itself and tells the original only so that its own chats see the overlap, and
/// `agentBindings`, the copy of this host's bindings for the original's own readers. With no
/// original neither has anyone to serve.
fn original_only(message: &Message, here: RunHere) -> Option<&'static str> {
    Some(match message {
        // `fanOutAgentLifecycle`: the client event is told here, the activity stamped and the
        // naming job continued from it.
        Message::AgentLifecycle { .. } if !(here.naming && here.activity) => "agentLifecycle",
        Message::Chat { event } if event.get("terminal").is_some() && !here.chats => "chat",
        Message::CancelNaming { .. } if !here.naming => "cancelNaming",
        Message::BranchChosen { .. } if !here.naming => "branchChosen",
        Message::NameChosen { .. } if !here.naming => "nameChosen",
        Message::StartNaming { .. } if !here.naming => "startNaming",
        _ => return None,
    })
}

/// What the original's `showChat` tells the clients for a chat a terminal shows: the chat's
/// lifecycle as `agent:lifecycle` (`fanOutAgentLifecycle`) or else `agent:bindings-changed`, and
/// `agent:bindings-changed` again for an account this host captured. Told here only with no
/// original, which tells them itself otherwise.
fn shown_chat_events(message: &Message) -> Vec<serde_json::Value> {
    use serde_json::json;
    let Message::Chat { event } = message else {
        return Vec::new();
    };
    let terminal = &event["terminal"];
    let (Some(workspace), true) = (event["workspaceId"].as_str(), terminal.is_object()) else {
        return Vec::new();
    };
    let changed = || {
        json!({
            "type": "agent:bindings-changed", "workspaceId": workspace,
            "occurredAt": crate::terminal::now(),
        })
    };
    let chat = &terminal["chat"];
    if !chat.is_object() {
        return vec![changed()];
    }
    let mut told = Vec::new();
    match terminal["lifecycle"].as_object() {
        Some(lifecycle) => {
            let mut agent = serde_json::Map::new();
            for (key, from) in [("agentId", "agentId"), ("sessionId", "agentSessionId")] {
                if let Some(value) = chat.get(from).filter(|v| !v.is_null()) {
                    agent.insert(key.into(), value.clone());
                }
            }
            let mut fields = json!({
                "workspaceId": workspace, "terminalId": terminal["id"], "agent": agent,
            });
            for (key, value) in lifecycle {
                fields[key] = value.clone();
            }
            fields["occurredAt"] = chat["at"].clone();
            told.extend(plain_event(&Message::AgentLifecycle { event: fields }));
        }
        None => told.push(changed()),
    }
    if terminal["login"].is_object() && terminal["account"].is_object() {
        told.push(changed());
    }
    told
}

/// A message whose event carries rows the original reads after the write.
fn reads_rows(message: &Message) -> bool {
    matches!(
        message,
        Message::Project { .. } | Message::Workspace { .. } | Message::TagFolders { .. }
    )
}

fn plain_event(message: &Message) -> Option<serde_json::Value> {
    use serde_json::json;
    const PORT: [&str; 7] = [
        "port",
        "pid",
        "processName",
        "terminalId",
        "workspaceId",
        "detectedAt",
        "address",
    ];
    Some(match message {
        Message::GitChanged {
            workspace_id,
            paths,
        } => {
            let mut event = json!({ "type": "git:changed", "workspaceId": workspace_id });
            if let Some(paths) = paths {
                event["paths"] = json!(paths);
            }
            event
        }
        Message::AgentLifecycle { event } => {
            let mut fields = pick(
                event,
                &[
                    "workspaceId",
                    "eventType",
                    "terminalId",
                    "agent",
                    "preview",
                    "occurredAt",
                ],
            );
            if let Some(agent) = fields.get_mut("agent") {
                *agent = pick(agent, &["agentId", "sessionId", "definitionId"]).into();
            }
            typed("agent:lifecycle", fields)
        }
        Message::AgentBindingsChanged {
            workspace_id,
            occurred_at,
        } => json!({
            "type": "agent:bindings-changed", "workspaceId": workspace_id, "occurredAt": occurred_at,
        }),
        Message::TerminalLifecycle { event } => {
            let keys: &[&str] = match event.get("eventType")?.as_str()? {
                "exit" => &[
                    "workspaceId",
                    "terminalId",
                    "eventType",
                    "exitCode",
                    "signal",
                    "occurredAt",
                ],
                "resumed" => &[
                    "workspaceId",
                    "terminalId",
                    "eventType",
                    "resumedTerminalId",
                    "label",
                    "occurredAt",
                ],
                _ => return None,
            };
            typed("terminal:lifecycle", pick(event, keys))
        }
        Message::PortChanged {
            event_type,
            port,
            label,
        } => json!({
            "type": "port:changed",
            "workspaceId": port.get("workspaceId")?,
            "eventType": event_type,
            "port": pick(port, &PORT),
            "label": if event_type == "add" { label.as_deref() } else { None },
            "occurredAt": crate::terminal::now(),
        }),
        Message::CreateSettled { event } => {
            typed("workspace:create-settled", event.as_object()?.clone())
        }
        Message::Chat { event } if event.get("listingChanged") == Some(&json!(true)) => json!({
            "type": "chat:sessions-changed",
            "workspaceId": event.get("workspaceId")?,
            "occurredAt": crate::terminal::now(),
        }),
        _ => return None,
    })
}

pub(crate) async fn live_chats(
    client: &reqwest::Client,
    upstream: &str,
    secret: &str,
) -> Option<crate::chat_reads::LiveSessions> {
    let response = client
        .get(format!("{upstream}/front-door/chat-live"))
        .bearer_auth(secret)
        .timeout(std::time::Duration::from_secs(2))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    serde_json::from_slice(&response.bytes().await.ok()?).ok()
}

/// A stand-in for the original's bridge route, which records what it was sent.
#[cfg(test)]
pub(crate) mod testing {
    use axum::{Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};

    pub(crate) type Seen = Arc<Mutex<Vec<(Option<String>, serde_json::Value)>>>;

    pub(crate) async fn server(status: StatusCode) -> (String, Seen) {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route(
                "/front-door/bridge",
                post(
                    |State((seen, status)): State<(Seen, StatusCode)>,
                     headers: HeaderMap,
                     body: String| async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        let value = serde_json::from_str(&body).unwrap_or_default();
                        if let Ok(mut seen) = seen.lock() {
                            seen.push((auth, value));
                        }
                        (status, r#"{"applied":1,"missing":[]}"#)
                    },
                ),
            )
            .with_state((seen.clone(), status));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        (base, seen)
    }
}

#[cfg(test)]
mod tests {
    use super::testing::server;
    use super::*;
    use axum::http::StatusCode;

    /// With no original, the clients hear the message here and nothing is posted (7-8c-2).
    #[tokio::test]
    async fn host_only_tells_the_clients_and_posts_nothing() {
        let (base, seen) = server(StatusCode::OK).await;
        let events = tokio::sync::broadcast::channel(8).0;
        let mut told = events.subscribe();
        let message = Message::AgentBindingsChanged {
            workspace_id: "w".into(),
            occurred_at: 1,
        };
        let only = Bridge::new(&base, "s".into(), reqwest::Client::new())
            .with_events(events.clone(), None)
            .host_only();
        only.publish(std::slice::from_ref(&message))
            .await
            .expect("told");
        assert!(
            told.try_recv()
                .is_ok_and(|event| event.contains("agent:bindings-changed"))
        );
        assert!(seen.lock().unwrap().is_empty(), "nothing posted");
        // Without events to tell them, it fails at once instead of waiting on no original.
        let silent = Bridge::new(&base, "s".into(), reqwest::Client::new()).host_only();
        assert!(
            silent
                .publish(std::slice::from_ref(&message))
                .await
                .is_err()
        );
        assert!(seen.lock().unwrap().is_empty());
        // Nor is one of its calls posted (7-8c-5): it fails at once.
        let input = serde_json::json!({});
        let call = silent.call("/trpc/x", &input, std::time::Duration::from_secs(5));
        let error = call.await.expect_err("no original");
        assert_eq!(error.to_string(), crate::front_door::NO_ORIGINAL);
        assert!(seen.lock().unwrap().is_empty());
        // Without the flag the original still hears it.
        let both = Bridge::new(&base, "s".into(), reqwest::Client::new()).with_events(events, None);
        both.publish(&[message]).await.expect("posted");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    /// With no original, what only it acts on fails by its kind instead of vanishing, and a
    /// settled create is told here (7-8c-2).
    #[tokio::test]
    async fn host_only_fails_what_only_the_original_runs() {
        let (base, seen) = server(StatusCode::OK).await;
        let events = tokio::sync::broadcast::channel(8).0;
        let only = Bridge::new(&base, "s".into(), reqwest::Client::new())
            .with_events(events.clone(), None)
            .host_only();
        let id = || "w".to_string();
        let cases = [
            (
                Message::AgentLifecycle {
                    event: serde_json::json!({ "workspaceId": "w", "eventType": "Start" }),
                },
                "agentLifecycle",
            ),
            (
                Message::Chat {
                    event: serde_json::json!({ "workspaceId": "w", "terminal": {} }),
                },
                "chat",
            ),
            (Message::CancelNaming { workspace_id: id() }, "cancelNaming"),
            (Message::BranchChosen { workspace_id: id() }, "branchChosen"),
            (Message::NameChosen { workspace_id: id() }, "nameChosen"),
            (
                Message::StartNaming {
                    workspace_id: id(),
                    prompt: "p".into(),
                    branch: None,
                    agent: None,
                },
                "startNaming",
            ),
        ];
        for (message, kind) in &cases {
            let error = only
                .publish(std::slice::from_ref(message))
                .await
                .expect_err(kind);
            assert_eq!(
                error.to_string(),
                format!("no original to run the {kind} message")
            );
        }
        // What this host runs itself is not lost: all of it with naming, activity and chats here.
        let all = RunHere {
            naming: true,
            activity: true,
            chats: true,
        };
        for (message, kind) in &cases {
            assert_eq!(original_only(message, all), None, "{kind}");
        }
        // An agent's lifecycle needs both the naming job and the activity stamp here.
        let lifecycle = &cases[0].0;
        for here in [
            RunHere {
                naming: false,
                ..all
            },
            RunHere {
                activity: false,
                ..all
            },
        ] {
            assert_eq!(original_only(lifecycle, here), Some("agentLifecycle"));
        }
        // A chat with a terminal needs the chat bindings here; the naming messages only naming.
        let none = RunHere {
            naming: false,
            activity: false,
            chats: false,
        };
        assert_eq!(
            original_only(
                &cases[1].0,
                RunHere {
                    chats: true,
                    ..none
                }
            ),
            None
        );
        for (message, kind) in &cases[2..] {
            assert_eq!(
                original_only(
                    message,
                    RunHere {
                        naming: true,
                        ..none
                    }
                ),
                None,
                "{kind}"
            );
        }
        // The copy of the bindings is for the original's own readers, and none runs.
        let bindings = Message::AgentBindings {
            workspace_id: id(),
            bindings: vec![],
        };
        only.publish(&[bindings]).await.expect("nothing to tell");
        // A checkpoint is for the original's own chats, and none runs.
        let checkpoint = Message::Checkpoint {
            session_id: "c".into(),
            workspace_id: id(),
            checkpoint: serde_json::json!({"step":"turnStarted","turnId":"t","before":null}),
        };
        only.publish(&[checkpoint]).await.expect("nothing to tell");
        let mut told = events.subscribe();
        let settled = Message::CreateSettled {
            event: serde_json::json!({ "workspaceId": "w", "ok": true, "occurredAt": 7 }),
        };
        only.publish(&[settled]).await.expect("told");
        let event: serde_json::Value =
            serde_json::from_str(&told.try_recv().expect("an event")).expect("json");
        assert_eq!(
            event,
            serde_json::json!({
                "type": "workspace:create-settled", "workspaceId": "w", "ok": true, "occurredAt": 7,
            })
        );
        assert!(seen.lock().unwrap().is_empty(), "nothing posted");
    }

    /// `showChat`'s client events, told here with no original (7-8c-0).
    #[test]
    fn a_shown_chat_tells_its_lifecycle_or_its_binding() {
        use serde_json::json;
        let shown = |terminal: serde_json::Value| {
            let events = shown_chat_events(&Message::Chat {
                event: json!({ "workspaceId": "w", "terminal": terminal }),
            });
            events
                .into_iter()
                .map(|mut event| {
                    if event["type"] == "agent:bindings-changed" {
                        event["occurredAt"] = json!(0);
                    }
                    event
                })
                .collect::<Vec<_>>()
        };
        let changed =
            json!({ "type": "agent:bindings-changed", "workspaceId": "w", "occurredAt": 0 });
        let chat = json!({ "sessionId": "c", "agentId": "claude", "agentSessionId": "a", "at": 9 });
        assert_eq!(
            shown(
                json!({ "id": "t", "chat": chat, "lifecycle": { "eventType": "Stop", "preview": "done" } })
            ),
            [json!({
                "type": "agent:lifecycle", "workspaceId": "w", "eventType": "Stop", "terminalId": "t",
                "agent": { "agentId": "claude", "sessionId": "a" }, "preview": "done", "occurredAt": 9,
            })]
        );
        assert_eq!(
            shown(json!({ "id": "t", "chat": chat, "lifecycle": null })),
            std::slice::from_ref(&changed)
        );
        assert_eq!(
            shown(json!({ "id": "t", "chat": null })),
            std::slice::from_ref(&changed)
        );
        // A captured account is told again; one this host found nothing for is not.
        let login = json!({ "agent": "claude", "profile": "", "apiKey": false });
        assert_eq!(
            shown(
                json!({ "id": "t", "chat": chat, "login": login, "account": { "agent": "claude" } })
            ),
            [changed.clone(), changed.clone()]
        );
        assert_eq!(
            shown(json!({ "id": "t", "chat": chat, "login": login, "account": null })),
            [changed]
        );
        assert!(
            shown_chat_events(&Message::Chat {
                event: json!({ "workspaceId": "w" })
            })
            .is_empty()
        );
    }

    #[tokio::test]
    async fn sends_the_messages_with_the_host_secret() {
        let (base, seen) = server(StatusCode::OK).await;
        let bridge = Bridge::new(&format!("{base}/"), "s3cret".into(), reqwest::Client::new());
        bridge
            .publish(&[
                Message::Project {
                    project_id: "p1".into(),
                    change: Change::Updated,
                },
                Message::Workspace {
                    workspace_id: "w1".into(),
                    change: WorkspaceChange::Created,
                },
                Message::GitStatus {
                    workspace_id: "w1".into(),
                },
                Message::CancelNaming {
                    workspace_id: "w1".into(),
                },
                Message::BranchChosen {
                    workspace_id: "w1".into(),
                },
            ])
            .await
            .expect("published");
        let seen = seen.lock().expect("seen").clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0.as_deref(), Some("Bearer s3cret"));
        assert_eq!(
            seen[0].1,
            serde_json::json!({ "messages": [
                { "kind": "project", "projectId": "p1", "change": "updated" },
                { "kind": "workspace", "workspaceId": "w1", "change": "created" },
                { "kind": "gitStatus", "workspaceId": "w1" },
                { "kind": "cancelNaming", "workspaceId": "w1" },
                { "kind": "branchChosen", "workspaceId": "w1" },
            ]})
        );
    }

    #[tokio::test]
    async fn many_messages_go_in_requests_the_bridge_takes() {
        let (base, seen) = server(StatusCode::OK).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let messages: Vec<Message> = (0..250)
            .map(|i| Message::GitStatus {
                workspace_id: format!("w{i}"),
            })
            .collect();
        bridge.publish(&messages).await.expect("published");
        let sizes: Vec<usize> = seen
            .lock()
            .expect("seen")
            .iter()
            .map(|(_, body)| body["messages"].as_array().map_or(0, Vec::len))
            .collect();
        assert_eq!(sizes, [100, 100, 50]);
    }

    /// The `updated` changes the stamps add are counted in the bridge's limit (7-11a).
    #[tokio::test]
    async fn stamps_do_not_push_a_full_batch_past_the_limit() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).expect("migrate");
        rusqlite::Connection::open(&path)
            .expect("open")
            .execute_batch(
                "insert into projects (id, repo_path, created_at) values ('p', '/r', 1);
                 insert into workspaces (id, project_id, worktree_path, branch, created_at)
                 values ('live', 'p', '/a', 'a', 1);",
            )
            .expect("seed");
        let (base, seen) = server(StatusCode::OK).await;
        let bridge =
            Bridge::new(&base, "s".into(), reqwest::Client::new()).with_activity(Some(path));
        let mut messages: Vec<Message> = (0..99)
            .map(|i| Message::GitStatus {
                workspace_id: format!("w{i}"),
            })
            .collect();
        messages.push(Message::AgentLifecycle {
            event: serde_json::json!({ "workspaceId": "live", "eventType": "Stop", "occurredAt": 60_000 }),
        });
        bridge.publish(&messages).await.expect("published");
        let sizes: Vec<usize> = seen
            .lock()
            .expect("seen")
            .iter()
            .map(|(_, body)| body["messages"].as_array().map_or(0, Vec::len))
            .collect();
        assert_eq!(sizes, [100, 1]);
    }

    #[tokio::test]
    async fn a_single_try_is_not_repeated() {
        let (base, seen) = server(StatusCode::INTERNAL_SERVER_ERROR).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let message = Message::CancelNaming {
            workspace_id: "w".into(),
        };
        let failed = bridge.publish_once(&[message], TIMEOUT).await;
        assert!(failed.is_err());
        assert_eq!(seen.lock().expect("seen").len(), 1);
    }

    #[tokio::test]
    async fn tries_twice_then_reports_the_failure() {
        let (base, seen) = server(StatusCode::INTERNAL_SERVER_ERROR).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let message = Message::GitStatus {
            workspace_id: "w".into(),
        };
        let failed = bridge.publish(&[message]).await;
        assert!(failed.is_err());
        assert_eq!(seen.lock().expect("seen").len(), 2);
    }

    #[tokio::test]
    async fn does_not_retry_a_refusal() {
        let (base, seen) = server(StatusCode::BAD_REQUEST).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        let message = Message::GitStatus {
            workspace_id: "w".into(),
        };
        assert!(bridge.publish(&[message]).await.is_err());
        assert_eq!(seen.lock().expect("seen").len(), 1);
    }

    /// `touchLocalWorkspaceActivity`'s rules for the lifecycle events this host sends (7-11a):
    /// a live workspace past the 30-second throttle is stamped, and its `updated` change follows
    /// the event; a throttled, archived or unknown one and a chat without a lifecycle event are
    /// not.
    #[tokio::test]
    async fn a_lifecycle_event_stamps_its_workspace_activity() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).expect("migrate");
        let conn = rusqlite::Connection::open(&path).expect("open");
        conn.execute_batch(
            "insert into projects (id, repo_path, created_at) values ('p', '/r', 1);
             insert into workspaces
               (id, project_id, worktree_path, branch, created_at, last_activity_at, archived_at)
             values ('live', 'p', '/a', 'a', 1, 1000, null), ('quiet', 'p', '/b', 'b', 1, 50000, null),
                    ('gone', 'p', '/c', 'c', 1, 1, 5);",
        )
        .expect("seed");
        let hook = |workspace: &str, at: i64| Message::AgentLifecycle {
            event: serde_json::json!({ "workspaceId": workspace, "eventType": "Stop", "occurredAt": at }),
        };
        let chat = |lifecycle: serde_json::Value| Message::Chat {
            event: serde_json::json!({
                "workspaceId": "live", "listingChanged": false,
                "terminal": { "id": "t", "chat": { "at": 99_000 }, "lifecycle": lifecycle },
            }),
        };
        let updated = |workspace: &str| Message::Workspace {
            workspace_id: workspace.into(),
            change: WorkspaceChange::Updated,
        };
        let sent = vec![
            hook("live", 31_000),
            hook("quiet", 60_000),
            hook("gone", 99_000),
            hook("none", 99_000),
            chat(serde_json::Value::Null),
            chat(serde_json::json!({ "eventType": "Stop" })),
        ];
        let out = touch_activity(path.clone(), &sent).await;
        assert_eq!(
            out,
            vec![
                sent[0].clone(),
                updated("live"),
                sent[1].clone(),
                sent[2].clone(),
                sent[3].clone(),
                sent[4].clone(),
                sent[5].clone(),
                updated("live"),
            ]
        );
        let at = |id: &str| -> Option<i64> {
            conn.query_row(
                "select last_activity_at from workspaces where id = ?1",
                [id],
                |r| r.get(0),
            )
            .expect("row")
        };
        assert_eq!(
            (at("live"), at("quiet"), at("gone")),
            (Some(99_000), Some(50_000), Some(1))
        );
        // Nothing to stamp: the messages go as they are.
        let plain = vec![Message::GitStatus {
            workspace_id: "live".into(),
        }];
        assert_eq!(touch_activity(path, &plain).await, plain);
    }

    /// What `showChat` wrote through the terminal calls, written here (7-11b): a shown chat's
    /// binding, its queue and its ports; none shown ends it.
    #[tokio::test]
    async fn a_shown_chat_is_written_into_this_hosts_layer() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).expect("migrate");
        let store = crate::terminal_agents::Store::open(path, dir.path().display().to_string())
            .expect("store");
        let ports = crate::ports::Ports::new(std::sync::Arc::new(crate::ports::system::Os));
        let show = |chat: serde_json::Value| {
            serde_json::json!({ "workspaceId": "w1", "listingChanged": false,
                "terminal": { "id": "t1", "chat": chat, "login": null, "lifecycle": null } })
        };
        let chat = serde_json::json!({
            "sessionId": "rust:c1", "agentId": "claude", "agentSessionId": "native", "pid": null,
            "eventType": "Start", "at": 5, "queuedPrompts": 2, "backgroundTasks": [],
        });
        show_chat(&store, &ports, &show(chat), None);
        let shown = store.get_chat("t1").expect("shown");
        assert_eq!(shown.chat_session_id.as_deref(), Some("rust:c1"));
        assert_eq!(
            (shown.last_event_type.as_str(), shown.last_event_at),
            ("Start", 5)
        );
        assert_eq!(
            (shown.queued_prompts, shown.background_tasks),
            (Some(2), None)
        );
        assert!(ports.is_chat_terminal("t1"));
        show_chat(&store, &ports, &show(serde_json::Value::Null), None);
        assert!(store.get_chat("t1").is_none());
    }

    /// A chat that takes its terminal with a login gets its account here, and the message tells
    /// the original so (7-11c-3); the same chat again, or a login the port leaves to the original,
    /// adds nothing.
    #[tokio::test]
    async fn a_shown_chat_gets_its_account_here() {
        let dir = tempfile::tempdir().expect("dir");
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join(".claude")).expect("home");
        std::fs::write(
            home.join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"default@example.com","accountUuid":"u-default"}}"#,
        )
        .expect("login");
        let home = home.to_str().expect("utf-8").to_owned();
        let path = dir.path().join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&path, &migrations, None, 1).expect("migrate");
        let store = crate::terminal_agents::Store::open(path, home.clone()).expect("store");
        let ports = crate::ports::Ports::new(std::sync::Arc::new(crate::ports::system::Os));
        let accounts = Some((home.clone(), crate::procedures::UsageEnv::default()));
        let message = |session: &str, profile: &str| Message::Chat {
            event: serde_json::json!({ "workspaceId": "w1", "listingChanged": false,
                "terminal": { "id": "t1", "lifecycle": null,
                    "login": { "agent": "claude", "profile": profile, "apiKey": false },
                    "chat": { "sessionId": session, "agentId": "claude", "agentSessionId": "n",
                        "pid": null, "eventType": "Start", "at": 5, "queuedPrompts": 0,
                        "backgroundTasks": [] } } }),
        };
        let account = |messages: Vec<Message>| match &messages[0] {
            Message::Chat { event } => event["terminal"].get("account").cloned(),
            _ => unreachable!(),
        };
        let first = show_chats(&store, &ports, accounts.clone(), &[message("rust:c1", "")]).await;
        assert_eq!(
            account(first).and_then(|a| a.get("email").cloned()),
            Some(serde_json::json!("default@example.com"))
        );
        let stored = store.get_chat("t1").and_then(|b| b.account);
        assert_eq!(
            stored.and_then(|a| a.get("directory").cloned()),
            Some(serde_json::json!(home.clone() + "/.claude"))
        );
        let again = show_chats(&store, &ports, accounts.clone(), &[message("rust:c1", "")]).await;
        assert_eq!(account(again), None, "the same chat keeps its account");
        assert!(store.get_chat("t1").and_then(|b| b.account).is_some());
        let unmodeled =
            show_chats(&store, &ports, accounts, &[message("rust:c2", "relative")]).await;
        assert_eq!(account(unmodeled), None, "the original captures it");
        let off = show_chats(&store, &ports, None, &[message("rust:c3", "")]).await;
        assert_eq!(account(off), None);
    }

    #[tokio::test]
    async fn sends_nothing_for_no_messages() {
        let (base, seen) = server(StatusCode::OK).await;
        let bridge = Bridge::new(&base, "s".into(), reqwest::Client::new());
        bridge.publish(&[]).await.expect("nothing to send");
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[test]
    fn a_deleted_workspace_is_sent_as_deleted() {
        let message = Message::Workspace {
            workspace_id: "w1".into(),
            change: WorkspaceChange::Deleted,
        };
        assert_eq!(
            serde_json::to_value(message).expect("json"),
            serde_json::json!({ "kind": "workspace", "workspaceId": "w1", "change": "deleted" })
        );
    }

    async fn workspace_delete(data: serde_json::Value) -> (Bridge, super::testing::Seen) {
        answering(WORKSPACE_DELETE, data).await
    }

    /// A stand-in for one of the original's routes, which answers `data` to every call.
    async fn answering(path: &str, data: serde_json::Value) -> (Bridge, super::testing::Seen) {
        use axum::{Router, routing::post};
        let seen: super::testing::Seen = Arc::default();
        let app = Router::new()
            .route(
                path,
                post(
                    |axum::extract::State((seen, data)): axum::extract::State<(
                        super::testing::Seen,
                        serde_json::Value,
                    )>,
                     body: String| async move {
                        let value = serde_json::from_str(&body).unwrap_or_default();
                        if let Ok(mut seen) = seen.lock() {
                            seen.push((None, value));
                        }
                        axum::Json(serde_json::json!({ "result": { "data": data } }))
                    },
                ),
            )
            .with_state((seen.clone(), data));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        (Bridge::new(&base, "s".into(), reqwest::Client::new()), seen)
    }

    #[tokio::test]
    async fn claims_checks_and_releases_a_workspace_for_a_destroy() {
        let (bridge, seen) = workspace_delete(serde_json::json!({ "claimed": true })).await;
        assert_eq!(
            bridge.claim_destroy("w1", "c1").await.expect("answered"),
            Ok(())
        );
        let (bridge, _) = workspace_delete(serde_json::json!({ "held": true })).await;
        assert!(bridge.check_destroy("w1", "c1").await.expect("answered"));
        let (bridge, released) = workspace_delete(serde_json::json!({ "released": true })).await;
        assert!(bridge.release_destroy("w1", "c1").await.expect("answered"));
        assert_eq!(
            seen.lock().expect("seen")[0].1,
            serde_json::json!({ "action": "claim", "workspaceId": "w1", "claim": "c1" })
        );
        assert_eq!(
            released.lock().expect("seen")[0].1,
            serde_json::json!({ "action": "release", "workspaceId": "w1", "claim": "c1" })
        );
    }

    #[tokio::test]
    async fn claims_a_restore_with_its_kind() {
        let (bridge, seen) = workspace_delete(serde_json::json!({ "claimed": true })).await;
        assert_eq!(
            bridge.claim_restore("w1", "r1").await.expect("answered"),
            Ok(())
        );
        assert_eq!(
            seen.lock().expect("seen")[0].1,
            serde_json::json!({
                "action": "claim", "workspaceId": "w1", "claim": "r1", "kind": "restore",
            })
        );
        let busy = serde_json::json!({ "claimed": false, "busy": "delete" });
        let (bridge, _) = workspace_delete(busy).await;
        assert_eq!(
            bridge.claim_restore("w1", "r1").await.expect("answered"),
            Err(WorkspaceBusy::Delete)
        );
    }

    #[tokio::test]
    async fn says_what_holds_a_workspace_it_could_not_claim() {
        for (busy, held) in [
            ("delete", WorkspaceBusy::Delete),
            ("restore", WorkspaceBusy::Restore),
        ] {
            let answer = serde_json::json!({ "claimed": false, "busy": busy });
            let (bridge, _) = workspace_delete(answer).await;
            assert_eq!(
                bridge.claim_destroy("w1", "c1").await.expect("answered"),
                Err(held)
            );
        }
        assert_eq!(
            WorkspaceBusy::Restore.message(),
            "This workspace is being restored"
        );
    }

    #[test]
    fn the_lock_holds_one_claim_per_workspace_until_it_is_released_or_lapses() {
        use WorkspaceBusy::{Delete, Restore};
        let lock = WorkspaceLock::new(std::time::Duration::from_secs(600));
        assert_eq!(lock.claim("w1", "c1", Delete), Ok(()));
        // The same claim again renews it; another claim or kind finds it busy.
        assert_eq!(lock.claim("w1", "c1", Delete), Ok(()));
        assert_eq!(lock.claim("w1", "c2", Delete), Err(Delete));
        assert_eq!(lock.claim("w1", "c1", Restore), Err(Delete));
        assert_eq!(lock.claim("w2", "r1", Restore), Ok(()));
        assert_eq!(lock.claim("w2", "c3", Delete), Err(Restore));
        assert!(lock.holds("w1", "c1") && !lock.holds("w1", "c2"));
        assert!(!lock.release("w1", "c2"));
        assert!(lock.release("w1", "c1"));
        assert!(!lock.holds("w1", "c1") && !lock.release("w1", "c1"));
        assert_eq!(lock.claim("w1", "c2", Delete), Ok(()));

        let lapsing = WorkspaceLock::new(std::time::Duration::ZERO);
        assert_eq!(lapsing.claim("w1", "c1", Delete), Ok(()));
        assert!(!lapsing.holds("w1", "c1") && !lapsing.release("w1", "c1"));
        assert_eq!(lapsing.claim("w1", "c2", Restore), Ok(()));
    }

    #[tokio::test]
    async fn the_guard_is_held_here_without_asking_the_original() {
        // An original that is not there: every call would fail.
        let bridge = Bridge::new("http://127.0.0.1:9", "s".into(), reqwest::Client::new())
            .with_workspace_lock();
        assert_eq!(
            bridge.claim_destroy("w1", "c1").await.expect("here"),
            Ok(())
        );
        assert_eq!(
            bridge.claim_restore("w1", "r1").await.expect("here"),
            Err(WorkspaceBusy::Delete)
        );
        assert!(bridge.check_destroy("w1", "c1").await.expect("here"));
        assert!(bridge.release_destroy("w1", "c1").await.expect("here"));
        assert!(!bridge.check_destroy("w1", "c1").await.expect("here"));
        assert!(bridge.close_chats("w1").await.is_err());
    }

    #[tokio::test]
    async fn gives_the_message_of_chats_that_did_not_stop() {
        let (bridge, _) = workspace_delete(serde_json::json!({ "error": null })).await;
        bridge.close_chats("w1").await.expect("closed");
        let failed = serde_json::json!({ "error": "agent did not stop" });
        let (bridge, _) = workspace_delete(failed).await;
        let error = bridge.close_chats("w1").await.expect_err("failed");
        assert_eq!(error.to_string(), "agent did not stop");
        for odd in [serde_json::json!({}), serde_json::json!({ "error": 1 })] {
            let (bridge, _) = workspace_delete(odd).await;
            assert!(bridge.close_chats("w1").await.is_err());
        }
    }

    #[tokio::test]
    async fn asks_the_original_to_launch_a_creates_agents() {
        let launched = serde_json::json!([
            { "ok": true, "kind": "terminal", "sessionId": "t1", "label": "Claude", "chatSessionId": "c1" },
            { "ok": false, "error": "no agent" },
        ]);
        let (bridge, seen) =
            answering(WORKSPACE_CREATE, serde_json::json!({ "agents": launched })).await;
        let launches = [
            serde_json::json!({ "agent": "claude", "prompt": "hi", "surface": "chat" }),
            serde_json::json!({ "agent": "codex", "prompt": "hi" }),
        ];
        let agents = bridge
            .launch_agents("w1", "l1", &launches, std::time::Duration::from_secs(5))
            .await
            .expect("launched");
        assert_eq!(serde_json::Value::Array(agents), launched);
        assert_eq!(
            seen.lock().expect("seen")[0].1,
            serde_json::json!({
                "action": "launchAgents", "workspaceId": "w1", "launchId": "l1",
                "launches": launches,
            })
        );
        for odd in [
            serde_json::json!({}),
            serde_json::json!({ "agents": [] }),
            serde_json::json!({ "agents": "x" }),
        ] {
            let (bridge, _) = answering(WORKSPACE_CREATE, odd).await;
            assert!(
                bridge
                    .launch_agents("w1", "l1", &launches, std::time::Duration::from_secs(5))
                    .await
                    .is_err()
            );
        }
    }

    #[test]
    fn sends_what_a_create_asks_of_the_original() {
        let naming = Message::StartNaming {
            workspace_id: "w1".into(),
            prompt: "fix the login".into(),
            branch: Some("calm-otter".into()),
            agent: None,
        };
        assert_eq!(
            serde_json::to_value(naming).expect("json"),
            serde_json::json!({
                "kind": "startNaming", "workspaceId": "w1", "prompt": "fix the login",
                "branch": "calm-otter", "agent": null,
            })
        );
        let event = serde_json::json!({ "workspaceId": "w1", "ok": true });
        let settled = Message::CreateSettled {
            event: event.clone(),
        };
        assert_eq!(
            serde_json::to_value(settled).expect("json"),
            serde_json::json!({ "kind": "createSettled", "event": event })
        );
    }

    #[test]
    fn keeps_the_secret_out_of_debug_output() {
        let bridge = Bridge::new("http://h", "s3cret".into(), reqwest::Client::new());
        assert!(!format!("{bridge:?}").contains("s3cret"));
    }
}
