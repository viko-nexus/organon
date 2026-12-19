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

use crate::ports::{Ports, system::Os};
use crate::procedures::Ctx;
use crate::pty_daemon::manifest::Namespace;
use crate::pty_daemon::supervisor::{Options, Supervisor};
use crate::terminal::launch::HostLaunch;
use crate::terminal::reaper::Reaper;
use crate::terminal::shell::Evidence;
use crate::terminal::{DaemonSocket, Hooks, Launch, LaunchRequest, Terminals};
use crate::terminal_agents::{Store, sweep};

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
        })
    }
}

pub struct TerminalLayer {
    pub supervisor: Arc<Supervisor>,
    pub terminals: Arc<Terminals>,
    pub ports: Arc<Ports>,
    pub store: Arc<Store>,
    pub app_home: Option<PathBuf>,
    /// `/terminal/*`, as `registerWorkspaceTerminalRoute` serves it.
    pub routes: axum::Router,
    reaper: Arc<Reaper>,
    started: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// What the sessions need from the rest of the layer.
struct LayerHooks {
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
        let hooks = Arc::new(LayerHooks {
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
