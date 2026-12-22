//! The terminal layer behind the front door (phase 13, 6-4d-4a): the pty daemon's supervisor,
//! the sessions with their routes, the reaper, the port scanner and the agent store, joined the
//! way host-service joins them. It runs only with `ORGANON_NEXT_TERMINALS=1`; until the switch
//! host-service keeps its own and this host passes every terminal call to it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;

use crate::bridge::{Bridge, Message};
use crate::ports::{PortEvent, Ports, system::Os};
use crate::procedures::Ctx;
use crate::pty_daemon::manifest::Namespace;
use crate::pty_daemon::supervisor::{Options, Supervisor};
use crate::terminal::launch::HostLaunch;
use crate::terminal::reaper::Reaper;
use crate::terminal::shell::Evidence;
use crate::terminal::{DaemonSocket, ExitEvent, Hooks, Launch, LaunchRequest, Terminals};
use crate::terminal_agents::hook::{Effects, Lifecycle};
use crate::terminal_agents::{Store, sweep};

/// The messages to the original's bridge, sent one batch after another in the order they were
/// queued: a binding's copy must arrive before the lifecycle event that readers act on.
const LIFECYCLE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Notifier {
    queue: Option<tokio::sync::mpsc::UnboundedSender<Vec<Message>>>,
    store: Arc<Store>,
    /// The bridge tells the `/events` clients itself, so an added port wants its label here.
    tells_clients: bool,
}

impl Notifier {
    fn new(bridge: Option<Bridge>, store: Arc<Store>) -> Self {
        let tells_clients = bridge.as_ref().is_some_and(Bridge::tells_clients);
        let queue = bridge.map(|bridge| {
            let (queue, mut batches) = tokio::sync::mpsc::unbounded_channel::<Vec<Message>>();
            tokio::spawn(async move {
                while let Some(batch) = batches.recv().await {
                    // A lifecycle event goes once: a second try after a slow answer would
                    // chime and touch the workspace twice.
                    let once = batch
                        .iter()
                        .any(|m| matches!(m, Message::AgentLifecycle { .. }));
                    let sent = if once {
                        bridge.publish_once(&batch, LIFECYCLE_TIMEOUT).await
                    } else {
                        bridge.publish(&batch).await
                    };
                    if let Err(error) = sent {
                        eprintln!("[terminal-layer] the bridge did not take an event: {error:#}");
                    }
                }
            });
            queue
        });
        Self {
            queue,
            store,
            tells_clients,
        }
    }

    fn send(&self, batch: Vec<Message>) {
        if let Some(queue) = &self.queue {
            let _ = queue.send(batch);
        }
    }

    /// The workspace's bindings as the store holds them now.
    fn bindings(&self, workspace: &str) -> Option<Message> {
        let bindings = match self.store.terminal_bindings(workspace) {
            Ok(bindings) => bindings,
            Err(error) => {
                eprintln!("[terminal-layer] bindings of {workspace}: {error:#}");
                return None;
            }
        };
        Some(Message::AgentBindings {
            workspace_id: workspace.to_owned(),
            bindings: bindings
                .iter()
                .filter_map(|b| serde_json::to_value(b).ok())
                .collect(),
        })
    }

    /// `broadcastTerminalLifecycle`.
    pub fn terminal_lifecycle(&self, event: serde_json::Value) {
        self.send(vec![Message::TerminalLifecycle { event }]);
    }

    /// `broadcastAgentBindingsChanged`, after the copy.
    pub fn bindings_changed(&self, workspace: &str, at: i64) {
        let mut batch: Vec<Message> = self.bindings(workspace).into_iter().collect();
        batch.push(Message::AgentBindingsChanged {
            workspace_id: workspace.to_owned(),
            occurred_at: at,
        });
        self.send(batch);
    }
}

/// `port:changed` for one scanner event, with an added port's label when this host tells the
/// clients itself.
async fn port_changed(
    ports: &Arc<Ports>,
    notifier: &Notifier,
    kind: &str,
    port: crate::ports::DetectedPort,
) -> Option<Message> {
    let label = if kind == "add" && notifier.tells_clients {
        let (ports, store, port) = (ports.clone(), notifier.store.clone(), port.clone());
        tokio::task::spawn_blocking(move || ports.label(&port, |id| root(&store, id)))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    Some(Message::PortChanged {
        event_type: kind.into(),
        port: serde_json::to_value(port).ok()?,
        label,
    })
}

/// The workspace's checkout, as `resolveWorkspaceRoot` reads it; `None` when it has none.
fn root(store: &Store, workspace: &str) -> Option<PathBuf> {
    use rusqlite::OptionalExtension;
    store
        .db(|c| {
            c.query_row(
                "select worktree_path from workspaces where id = ?1",
                [workspace],
                |r| r.get::<_, String>(0),
            )
            .optional()
        })
        .ok()
        .flatten()
        // `getLabelsForWorkspace` reads no labels for an empty root.
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// What a recorded hook sets off, in the original until its parts move.
struct LayerEffects {
    notifier: Notifier,
    bridge: Option<Bridge>,
}

impl Effects for LayerEffects {
    fn capture_account(
        &self,
        agent: Option<&str>,
        profile: &str,
        api_key: bool,
    ) -> BoxFuture<'static, Option<serde_json::Value>> {
        let Some(bridge) = self.bridge.clone() else {
            return Box::pin(async { None });
        };
        let input = serde_json::json!({ "agentId": agent, "profile": profile, "apiKey": api_key });
        Box::pin(async move {
            bridge
                .call(
                    "/front-door/session-account",
                    &input,
                    Duration::from_secs(10),
                )
                .await
                .ok()
                .filter(|account| !account.is_null())
        })
    }

    fn bindings_changed(&self, workspace: &str, at: i64) {
        self.notifier.bindings_changed(workspace, at);
    }

    fn lifecycle(&self, event: Lifecycle) {
        let mut batch: Vec<Message> = self
            .notifier
            .bindings(&event.workspace_id)
            .into_iter()
            .collect();
        if let Ok(event) = serde_json::to_value(&event) {
            batch.push(Message::AgentLifecycle { event });
        }
        self.notifier.send(batch);
    }
}

/// The supervisor's `listSessions` default.
const LIST_TIMEOUT: Duration = Duration::from_millis(1500);

/// What the layer is built from: the front door's environment, which is host-service's.
pub struct Config {
    pub db_path: PathBuf,
    pub namespace: Namespace,
    /// Electron run as Node (`ORGANON_NEXT_NODE`), as host-service runs the daemon.
    pub node: PathBuf,
    pub node_args: Vec<String>,
    /// `pty-daemon.js` (`ORGANON_PTY_DAEMON_SCRIPT_PATH`).
    pub script: PathBuf,
    /// `resolveAppHomeDir()`.
    pub app_home: Option<PathBuf>,
    /// `HOME`, which bounds the transcript paths a hook may name.
    pub home: String,
    /// `getHostAgentHookUrl()`.
    pub hook_url: String,
    pub development: bool,
    /// Tests: `/bin/sh` with a plain prompt instead of the user's login shell.
    pub plain_shell: bool,
    /// Tests: whether this host reaches `trustd`, instead of asking `security`.
    pub host_trustd: Option<bool>,
    /// The original's event bus, naming jobs and account capture (6-4d-4b).
    pub bridge: Option<Bridge>,
}

impl Config {
    /// None unless `ORGANON_NEXT_TERMINALS=1` and everything the layer needs is set.
    pub fn from_env(ctx: &Ctx, get: impl Fn(&str) -> Option<String>) -> Option<Self> {
        if get("ORGANON_NEXT_TERMINALS").as_deref() != Some("1") {
            return None;
        }
        let home = ctx.home.clone()?;
        let organization = ctx.organization_id.clone()?;
        let tmp = ctx.tmpdir.clone()?;
        let hook_url = match get("HOST_SERVICE_PUBLIC_ENDPOINT") {
            Some(endpoint) => format!("{endpoint}/trpc/notifications.hook"),
            None => format!(
                "http://127.0.0.1:{}/trpc/notifications.hook",
                get("ORGANON_NEXT_HOST_PORT")?
            ),
        };
        Some(Self {
            db_path: ctx.db_path.clone()?,
            namespace: Namespace::new(
                &organization,
                get("ORGANON_HOME_DIR").as_deref(),
                &home,
                get("ORGANON_RUN_DIR").as_deref(),
                std::path::Path::new(&tmp),
            ),
            node: get("ORGANON_NEXT_NODE")?.into(),
            node_args: Vec::new(),
            script: get("ORGANON_PTY_DAEMON_SCRIPT_PATH")?.into(),
            app_home: ctx.app_home().map(PathBuf::from),
            home,
            hook_url,
            development: get("NODE_ENV").as_deref() == Some("development")
                && get("ORGANON_PTY_DAEMON_ADOPT_IN_DEV").as_deref() != Some("1"),
            plain_shell: false,
            host_trustd: None,
            bridge: ctx.bridge.clone(),
        })
    }
}

pub struct TerminalLayer {
    pub supervisor: Arc<Supervisor>,
    pub terminals: Arc<Terminals>,
    pub ports: Arc<Ports>,
    pub store: Arc<Store>,
    pub app_home: Option<PathBuf>,
    pub notifier: Notifier,
    effects: LayerEffects,
    /// `/terminal/*`, as `registerWorkspaceTerminalRoute` serves it.
    pub routes: axum::Router,
    reaper: Arc<Reaper>,
    started: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// What the sessions need from the rest of the layer.
struct LayerHooks {
    notifier: Notifier,
    launch: Arc<HostLaunch>,
    plain_shell: bool,
    evidence: Arc<Evidence>,
    ports: Arc<Ports>,
    store: Arc<Store>,
    supervisor: Arc<Supervisor>,
    app_home: Option<PathBuf>,
}

impl Hooks for LayerHooks {
    fn launch(&self, request: LaunchRequest) -> BoxFuture<'static, Result<Launch>> {
        if self.plain_shell {
            let mut env = serde_json::Map::new();
            env.insert("PS1".into(), "$ ".into());
            env.insert("PATH".into(), "/usr/bin:/bin".into());
            env.insert(
                "ORGANON_TERMINAL_ID".into(),
                request.terminal_id.clone().into(),
            );
            return Box::pin(async {
                Ok(Launch {
                    shell: "/bin/sh".into(),
                    argv: Vec::new(),
                    env,
                    ready_marker: false,
                })
            });
        }
        let launch = self.launch.clone();
        Box::pin(async move { launch.launch(request).await })
    }

    fn shell_evidence(&self) -> Option<Arc<Evidence>> {
        Some(self.evidence.clone())
    }

    fn harness_transcript(
        &self,
        terminal: &str,
        budget: usize,
    ) -> BoxFuture<'static, Option<String>> {
        let (store, home, terminal) = (
            self.store.clone(),
            self.app_home.clone(),
            terminal.to_owned(),
        );
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                store.live_harness_transcript(&terminal, home.as_deref(), budget)
            })
            .await
            .ok()
            .flatten()
        })
    }

    fn watch_ports(&self, terminal: &str, workspace: &str, pid: i64) {
        self.ports
            .upsert_session(terminal, workspace, i32::try_from(pid).ok());
    }

    fn forget_ports(&self, terminal: &str) {
        self.ports.unregister_session(terminal);
    }

    fn watched_ports(&self) -> Vec<String> {
        self.ports.registered_terminals()
    }

    fn chat_port_terminal(&self, terminal: &str) -> bool {
        self.ports.is_chat_terminal(terminal)
    }

    fn output(&self, terminal: &str, bytes: &[u8]) {
        self.ports
            .check_output_for_hint(terminal, &String::from_utf8_lossy(bytes));
    }

    fn exited(&self, event: &ExitEvent) {
        self.notifier.send(vec![Message::TerminalLifecycle {
            event: serde_json::json!({
                "workspaceId": event.workspace_id,
                "terminalId": event.terminal_id,
                "eventType": "exit",
                "exitCode": event.exit_code,
                "signal": event.signal,
                "occurredAt": event.occurred_at,
            }),
        }]);
    }

    fn daemon_lost(&self, terminals: Vec<String>) {
        let (store, supervisor) = (self.store.clone(), self.supervisor.clone());
        tokio::spawn(async move {
            let alive = move || -> BoxFuture<'static, Option<HashSet<String>>> {
                let supervisor = supervisor.clone();
                Box::pin(async move {
                    let list = supervisor.list_sessions(LIST_TIMEOUT).await?;
                    Some(list.into_iter().filter(|s| s.alive).map(|s| s.id).collect())
                })
            };
            sweep::after_daemon_loss(&store, &terminals, alive, sweep::ATTEMPTS, sweep::DELAY)
                .await;
        });
    }
}

impl TerminalLayer {
    /// Needs a tokio runtime and the migrated database: the store loads its live rows.
    pub fn open(config: Config) -> Result<Arc<Self>> {
        let store = Arc::new(
            Store::open(config.db_path.clone(), config.home.clone())
                .context("terminal agent store")?,
        );
        let supervisor = Supervisor::new(Options {
            namespace: config.namespace,
            node: config.node,
            node_args: config.node_args,
            script: config.script,
            // The front door's environment drops it; the daemon is a Node script.
            env: vec![("ELECTRON_RUN_AS_NODE".into(), "1".into())],
            auto_update: true,
            kill_stale_for_dev: config.development,
            host_trustd: config.host_trustd,
        });
        let ports = Ports::new(Arc::new(Os));
        let notifier = Notifier::new(config.bridge.clone(), store.clone());
        let hooks = Arc::new(LayerHooks {
            notifier: notifier.clone(),
            launch: Arc::new(HostLaunch {
                db_path: config.db_path.clone(),
                home: config.app_home.clone(),
                hook_url: config.hook_url,
            }),
            plain_shell: config.plain_shell,
            evidence: Arc::new(Evidence::new(config.app_home.clone())),
            ports: ports.clone(),
            store: store.clone(),
            supervisor: supervisor.clone(),
            app_home: config.app_home.clone(),
        });
        let terminals = Terminals::new(
            config.db_path,
            DaemonSocket::Supervisor(supervisor.clone()),
            hooks,
        );
        Ok(Arc::new(Self {
            routes: crate::terminal::routes::router(terminals.clone()),
            reaper: Reaper::new(terminals.clone()),
            supervisor,
            terminals,
            ports,
            store,
            app_home: config.app_home,
            effects: LayerEffects {
                notifier: notifier.clone(),
                bridge: config.bridge,
            },
            notifier,
            started: Mutex::default(),
        }))
    }

    /// `startDaemonBootstrap` and `startTerminalReaper`, once.
    pub fn start(self: &Arc<Self>) {
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if started.is_some() {
            return;
        }
        let supervisor = self.supervisor.clone();
        tokio::spawn(async move {
            match supervisor.ensure().await {
                Ok(instance) => println!(
                    "[supervisor] bootstrap OK pid={} version={}",
                    instance.pid, instance.running_version
                ),
                Err(error) => eprintln!("[supervisor] bootstrap failed: {error:#}"),
            }
        });
        *started = Some(self.reaper.start());
        self.relay_ports();
        self.relay_bindings();
    }

    /// The hook's effects.
    pub fn effects(&self) -> &dyn Effects {
        &self.effects
    }

    /// `port:changed` for the scanner's adds and removes, as the original's bus does.
    fn relay_ports(&self) {
        let (mut events, notifier) = (self.ports.subscribe(), self.notifier.clone());
        let ports = self.ports.clone();
        tokio::spawn(async move {
            loop {
                let (kind, port) = match events.recv().await {
                    Ok(PortEvent::Add(port)) => ("add", port),
                    Ok(PortEvent::Remove(port)) => ("remove", port),
                    // shortcut: missed events stay missed; the renderer refetches its ports
                    // on reconnect and every few minutes.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                };
                if let Some(message) = port_changed(&ports, &notifier, kind, port).await {
                    notifier.send(vec![message]);
                }
            }
        });
    }

    /// The original's copy of the bindings, after every change of the store.
    fn relay_bindings(&self) {
        let (mut changes, notifier) = (self.store.subscribe(), self.notifier.clone());
        tokio::spawn(async move {
            loop {
                match changes.recv().await {
                    Ok(workspace) => {
                        if let Some(copy) = notifier.bindings(&workspace) {
                            notifier.send(vec![copy]);
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let store = notifier.store.clone();
                        let all = tokio::task::spawn_blocking(move || store.binding_workspaces());
                        let Ok(Ok(workspaces)) = all.await else {
                            continue;
                        };
                        for workspace in workspaces {
                            if let Some(copy) = notifier.bindings(&workspace) {
                                notifier.send(vec![copy]);
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        });
    }
}

#[cfg(test)]
impl TerminalLayer {
    /// The reaper first: a pass after the daemon stops would start another.
    pub async fn stop(&self) {
        if let Some(reaper) = self
            .started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            reaper.abort();
        }
        self.ports.stop();
        self.supervisor.stop().await;
    }
}

impl Drop for TerminalLayer {
    fn drop(&mut self) {
        if let Some(reaper) = self
            .started
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            reaper.abort();
        }
        self.ports.stop();
    }
}

#[cfg(test)]
mod port_label_tests {
    use super::*;

    #[tokio::test]
    async fn an_added_port_carries_its_label_when_this_host_tells_clients() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("host.db");
        let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../app/packages/host-service/drizzle");
        crate::migrate::migrate(&db, &migrations, None, 1).unwrap();
        let worktree = dir.path().join("tree");
        std::fs::create_dir_all(worktree.join(".organon")).unwrap();
        std::fs::write(
            worktree.join(".organon/ports.json"),
            r#"{"ports":[{"port":3000,"label":"web"}]}"#,
        )
        .unwrap();
        rusqlite::Connection::open(&db)
            .unwrap()
            .execute(
                "insert into workspaces (id, worktree_path, type, name, created_at)
                 values ('w1', ?1, 'local', 'one', 1), ('w2', '', 'local', 'two', 1)",
                [worktree.to_str().unwrap()],
            )
            .unwrap();
        let store = Arc::new(Store::open(db, dir.path().display().to_string()).unwrap());
        let ports = Ports::new(Arc::new(Os));
        let port = |workspace: &str| crate::ports::DetectedPort {
            port: 3000,
            pid: 1,
            process_name: "node".into(),
            terminal_id: "t1".into(),
            workspace_id: workspace.into(),
            detected_at: 1,
            address: "127.0.0.1".into(),
        };
        let label = |message: Option<Message>| match message {
            Some(Message::PortChanged { label, .. }) => label,
            other => panic!("not a port: {other:?}"),
        };
        let telling = Notifier {
            queue: None,
            store: store.clone(),
            tells_clients: true,
        };
        let add = port_changed(&ports, &telling, "add", port("w1")).await;
        assert_eq!(label(add), Some("web".into()));
        let remove = port_changed(&ports, &telling, "remove", port("w1")).await;
        assert_eq!(label(remove), None);
        // An empty checkout path has no labels, as in the original.
        let empty = port_changed(&ports, &telling, "add", port("w2")).await;
        assert_eq!(label(empty), None);
        let quiet = Notifier {
            queue: None,
            store,
            tells_clients: false,
        };
        assert_eq!(
            label(port_changed(&ports, &quiet, "add", port("w1")).await),
            None
        );
        ports.stop();
    }
}
