//! The terminal reaper (`terminal/reaper/reaper.ts`): every five minutes it kills daemon sessions
//! whose row is gone or ended, ends the rows whose shell the daemon lost, and keeps the port
//! scanner on the daemon's live sessions (more often in the first 90 s after a start).

use super::lifecycle::{self, MissingObservations, Row, State};
use super::{Terminals, mark_agent_ended, now};

use crate::pty_daemon::probe::SessionInfo;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use rusqlite::params;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REAP_INTERVAL: Duration = Duration::from_secs(5 * 60);
pub const PORT_SCAN_WARMUP: [u64; 6] = [2, 5, 10, 20, 45, 90];
/// A new row's shell may not be listed by the daemon yet.
pub const STALE_ACTIVE_GRACE_MS: i64 = 60_000;

/// Active rows the daemon no longer lists: resumable ones, and ones a dispose was asked for.
pub fn plan_missing(
    alive: &HashSet<String>,
    rows: &HashMap<String, Row>,
    is_live: impl Fn(&str) -> bool,
    now: i64,
    grace_ms: i64,
) -> (Vec<String>, Vec<String>) {
    let (mut recoverable, mut disposed) = (Vec::new(), Vec::new());
    for (id, row) in rows {
        if row.status != "active" || alive.contains(id) || is_live(id) {
            continue;
        }
        if row.created_at.is_some_and(|at| now - at < grace_ms) {
            continue;
        }
        // One the user killed must not come back as a resume candidate.
        if row.dispose_requested_at.is_some() {
            disposed.push(id.clone());
        } else {
            recoverable.push(id.clone());
        }
    }
    recoverable.sort();
    disposed.sort();
    (recoverable, disposed)
}

/// Kill it even while the daemon lists it: ended, disposed or without a workspace.
pub fn should_reap(row: &Row) -> bool {
    lifecycle::state(Some(row)) != State::Active || row.origin_workspace_id.is_none()
}

#[derive(Debug, Default, PartialEq)]
pub struct PortPlan {
    pub register: Vec<(String, String, i64)>,
    pub unregister: Vec<String>,
}

/// Watch every live daemon session with an active row that nothing watches yet; stop watching
/// one the daemon no longer lists.
pub fn plan_ports(
    live: &[SessionInfo],
    rows: &HashMap<String, Row>,
    registered: &[String],
    is_live: impl Fn(&str) -> bool,
) -> PortPlan {
    let alive: HashSet<&str> = live.iter().map(|s| s.id.as_str()).collect();
    let watched: HashSet<&str> = registered.iter().map(String::as_str).collect();
    let register = live
        .iter()
        .filter(|s| !watched.contains(s.id.as_str()) && !is_live(&s.id))
        .filter_map(|s| {
            let row = rows.get(&s.id)?;
            let workspace = row.origin_workspace_id.clone()?;
            (lifecycle::state(Some(row)) == State::Active).then(|| (s.id.clone(), workspace, s.pid))
        })
        .collect();
    let unregister = registered
        .iter()
        .filter(|id| !alive.contains(id.as_str()) && !is_live(id))
        .cloned()
        .collect();
    PortPlan {
        register,
        unregister,
    }
}

type PortSync =
    Shared<BoxFuture<'static, Result<(Vec<SessionInfo>, HashMap<String, Row>), String>>>;

pub struct Reaper {
    terminals: Arc<Terminals>,
    rowless: Mutex<HashSet<String>>,
    missing: Mutex<MissingObservations>,
    running: Mutex<bool>,
    sync: Mutex<Option<PortSync>>,
}

impl Reaper {
    pub fn new(terminals: Arc<Terminals>) -> Arc<Self> {
        Arc::new(Self {
            terminals,
            rowless: Mutex::default(),
            missing: Mutex::default(),
            running: Mutex::new(false),
            sync: Mutex::new(None),
        })
    }

    fn is_live(&self, id: &str) -> bool {
        self.terminals.is_live(id)
    }

    /// Ends the rows whose shell is gone: resumable ones keep their agent as a resume candidate,
    /// disposed ones are marked so.
    pub fn reconcile_missing(
        &self,
        live: &[SessionInfo],
        rows: &HashMap<String, Row>,
        confirmed: Option<&HashSet<String>>,
    ) -> anyhow::Result<usize> {
        let (mut recoverable, disposed) = plan_missing(
            &Terminals::alive_ids(live),
            rows,
            |id| self.is_live(id),
            now(),
            STALE_ACTIVE_GRACE_MS,
        );
        if let Some(confirmed) = confirmed {
            recoverable.retain(|id| confirmed.contains(id));
        }
        if recoverable.is_empty() && disposed.is_empty() {
            return Ok(0);
        }
        let ended = now();
        let (recovered, marked) = self.terminals.db(|conn| {
            let tx = conn.unchecked_transaction()?;
            let mut recovered = 0;
            for id in &recoverable {
                let current = super::row(&tx, id)?;
                if lifecycle::state(current.as_ref()) != State::Active
                    || current.and_then(|r| r.created_at) != rows.get(id).and_then(|r| r.created_at)
                    || self.is_live(id)
                {
                    continue;
                }
                mark_agent_ended(&tx, id, "terminal-exited", ended)?;
                recovered += 1;
            }
            let mut marked = 0;
            for id in &disposed {
                let changed = tx.execute(
                    "update terminal_sessions set status = 'disposed', ended_at = ?2
                      where id = ?1 and status = 'active' and dispose_requested_at is not null",
                    params![id, ended],
                )?;
                if changed > 0 {
                    marked += 1;
                    tx.execute(
                        "update terminal_agent_bindings set ended_at = ?2, end_reason = 'disposed'
                          where terminal_id = ?1 and ended_at is null",
                        params![id, ended],
                    )?;
                }
            }
            tx.commit()?;
            Ok((recovered, marked))
        })?;
        let total = recovered + marked;
        if total > 0 {
            println!(
                "[host-service] terminal reaper: reconciled {total} daemon-lost session(s) ({recovered} recoverable, {marked} disposed)"
            );
        }
        Ok(total)
    }

    /// The daemon's live sessions and the rows, with the port scanner brought in line. Callers at
    /// the same time share one run, so none sees a list the other just changed.
    pub async fn sync_ports(
        self: &Arc<Self>,
    ) -> Result<(Vec<SessionInfo>, HashMap<String, Row>), String> {
        let run = {
            let mut slot = self
                .sync
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(running) = slot.clone() {
                running
            } else {
                let me = self.clone();
                let run = async move {
                    let result = me.run_sync().await.map_err(|e| e.to_string());
                    *me.sync
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                    result
                }
                .boxed()
                .shared();
                *slot = Some(run.clone());
                run
            }
        };
        run.await
    }

    async fn run_sync(&self) -> anyhow::Result<(Vec<SessionInfo>, HashMap<String, Row>)> {
        let daemon = self.terminals.daemon().await?;
        let live: Vec<SessionInfo> = daemon
            .list()
            .await?
            .into_iter()
            .filter(|s| s.alive)
            .collect();
        let rows = self.terminals.db(super::rows)?;
        let hooks = &self.terminals.hooks;
        let plan = plan_ports(&live, &rows, &hooks.watched_ports(), |id| {
            self.is_live(id) || hooks.chat_port_terminal(id)
        });
        for (terminal, workspace, pid) in &plan.register {
            hooks.watch_ports(terminal, workspace, *pid);
        }
        if !plan.register.is_empty() {
            println!(
                "[host-service] port-scan sync: registered {} unattached daemon session(s) for scanning",
                plan.register.len()
            );
        }
        for terminal in &plan.unregister {
            hooks.forget_ports(terminal);
        }
        Ok((live, rows))
    }

    /// One pass. A rowless session is killed only when the next pass still finds it rowless.
    pub async fn pass(self: &Arc<Self>, observe_missing: bool) -> Result<(usize, usize), String> {
        let (live, rows) = self.sync_ports().await?;
        if observe_missing {
            let (recoverable, _) = plan_missing(
                &Terminals::alive_ids(&live),
                &rows,
                |id| self.is_live(id),
                now(),
                STALE_ACTIVE_GRACE_MS,
            );
            let candidates: HashMap<String, Row> = recoverable
                .into_iter()
                .filter_map(|id| rows.get(&id).map(|r| (id, r.clone())))
                .collect();
            let confirmed = self
                .missing
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .confirm(&candidates);
            if let Err(error) = self.reconcile_missing(&live, &rows, Some(&confirmed)) {
                self.missing
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .reset();
                eprintln!("[host-service] missing-session reconciliation failed: {error}");
            }
        }
        if live.is_empty() {
            self.rowless
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            return Ok((0, 0));
        }
        let pending = self
            .rowless
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut orphans = Vec::new();
        let mut still_rowless = HashSet::new();
        for session in &live {
            match rows.get(&session.id) {
                // A command session has no row while it runs (phase 33).
                None if self
                    .terminals
                    .session(&session.id)
                    .is_some_and(|s| s.command) => {}
                // One a crashed host left: nothing restores it, so it goes at once.
                None if session.id.starts_with(super::COMMAND_PREFIX) => {
                    orphans.push((session.id.clone(), true));
                }
                None if pending.contains(&session.id) => orphans.push((session.id.clone(), true)),
                None => {
                    still_rowless.insert(session.id.clone());
                }
                Some(row) if should_reap(row) => orphans.push((session.id.clone(), false)),
                Some(_) => {}
            }
        }
        let (mut reaped, mut failed) = (0, 0);
        for (id, rowless) in orphans {
            if self
                .terminals
                .dispose_and_wait(&id)
                .await
                .daemon_close_succeeded
            {
                reaped += 1;
                continue;
            }
            failed += 1;
            // A failed kill keeps its place, so the next pass retries it.
            if rowless {
                still_rowless.insert(id);
            }
        }
        *self
            .rowless
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = still_rowless;
        Ok((reaped, failed))
    }

    fn run(self: &Arc<Self>, observe_missing: bool) {
        {
            let mut running = self
                .running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *running {
                return;
            }
            *running = true;
        }
        let me = self.clone();
        tokio::spawn(async move {
            match me.pass(observe_missing).await {
                Ok((reaped, failed)) if reaped > 0 || failed > 0 => {
                    println!("[host-service] terminal reaper: {reaped} reaped, {failed} failed");
                }
                Ok(_) => {}
                Err(error) => {
                    me.missing
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .reset();
                    eprintln!("[host-service] terminal reaper failed: {error}");
                }
            }
            *me.running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = false;
        });
    }

    /// A pass now (without the missing-row check), then every five minutes; port-scan syncs
    /// alone at 2 to 90 s. Abort the handle to stop.
    pub fn start(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let me = self.clone();
        tokio::spawn(async move {
            me.run(false);
            // Held here, so stopping the reaper stops them too.
            let mut warmups = tokio::task::JoinSet::new();
            for delay in PORT_SCAN_WARMUP {
                let warm = me.clone();
                warmups.spawn(async move {
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    if let Err(error) = warm.sync_ports().await {
                        eprintln!("[host-service] port-scan warm-up sync failed: {error}");
                    }
                });
            }
            let mut tick = tokio::time::interval(REAP_INTERVAL);
            tick.tick().await;
            loop {
                tick.tick().await;
                me.run(true);
            }
        })
    }
}
