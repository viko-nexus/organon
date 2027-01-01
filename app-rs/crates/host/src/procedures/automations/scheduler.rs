//! Fires due schedules (main/lib/automations/scheduler.ts, moved in phase 29). Each due schedule
//! moves to its next occurrence after now before its run starts, so a backlog collapses into one
//! run; the run table's unique index on `(automation, scheduled time)` is the second guard.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use super::dispatcher::{self, Cause, Outcome};
use super::store;

pub(crate) const INTERVAL: Duration = Duration::from_secs(30);
/// A run this late was due while Organon was closed or the Mac slept.
pub(crate) const MISSED_AFTER_MS: i64 = 10 * 60_000;

#[derive(Default)]
struct Hold {
    since: Option<i64>,
    last: Option<(i64, i64)>,
}

/// The scheduler's state for one host run: the hold the desktop's resource guard sets, the wake
/// the desktop forwards, and one tick at a time.
#[derive(Default)]
pub(crate) struct Scheduler {
    hold: Mutex<Hold>,
    ticking: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Tick {
    pub dispatched: Vec<Outcome>,
    pub missed: usize,
}

fn floor_to_minute(ms: i64) -> i64 {
    ms.div_euclid(60_000) * 60_000
}

impl Scheduler {
    /// Due runs wait; the time held does not make them missed.
    pub(crate) fn hold(&self, now: i64) {
        let mut hold = self
            .hold
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hold.since.get_or_insert(now);
    }

    pub(crate) fn release(&self, now: i64) {
        let mut hold = self
            .hold
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(since) = hold.since.take() {
            hold.last = Some((since, now));
            drop(hold);
            self.wake.notify_one();
        }
    }

    /// The Mac woke or was unlocked: tick now.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    fn held(&self, from: i64, to: i64) -> Option<i64> {
        let hold = self
            .hold
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if hold.since.is_some() {
            return None;
        }
        Some(
            hold.last
                .map_or(0, |(start, end)| (to.min(end) - from.max(start)).max(0)),
        )
    }

    /// One pass over the due schedules at `at`. A tick that overlaps a running one waits for it,
    /// and then finds nothing due. `env` is built only when a schedule is due.
    pub(crate) async fn tick<F, Fut>(&self, db: &Path, at: i64, env: F) -> Tick
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = dispatcher::Env>,
    {
        let _one = self.ticking.lock().await;
        let mut result = Tick::default();
        if self.held(at, at).is_none() {
            return result;
        }
        let due = super::with_db(db.to_owned(), false, move |c| {
            if let Err(error) = store::report_unreadable(c, at) {
                eprintln!("[automations] could not check the schedules: {error:?}");
            }
            store::due(c, at)
        })
        .await;
        let due = match due {
            Ok(due) if due.is_empty() => return result,
            Ok(due) => due,
            Err(error) => {
                eprintln!("[automations] could not read due schedules: {error:?}");
                return result;
            }
        };
        let env = &env().await;
        let mut starts = Vec::new();
        for schedule in due {
            let (trigger, config, automation_id) = (
                schedule.trigger_id.clone(),
                schedule.config.clone(),
                schedule.automation_id.clone(),
            );
            let automation = super::with_db(env.db.clone(), true, move |c| {
                store::advance(c, &trigger, store::next_run(&config, at), at)?;
                store::get(c, &automation_id)
            })
            .await;
            let Ok(automation) = automation else {
                continue;
            };
            let cause = Cause {
                trigger_id: Some(schedule.trigger_id.clone()),
                scheduled_for: floor_to_minute(schedule.next_run_at),
            };
            let held = self.held(schedule.next_run_at, at).unwrap_or(0);
            if at - schedule.next_run_at - held > MISSED_AFTER_MS {
                dispatcher::record_missed(env, &automation, &cause).await;
                result.missed += 1;
                continue;
            }
            starts.push(async move { dispatcher::dispatch(env, &automation, &cause).await });
        }
        result.dispatched = futures_util::future::join_all(starts).await;
        result
    }

    /// Ticks at once, every 30 s and on each wake, for as long as this host runs. `env` is read
    /// again for each tick that starts runs, as the chat setting can change.
    pub(crate) async fn run<F, Fut>(&self, db: &Path, now: impl Fn() -> i64, env: F)
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = dispatcher::Env>,
    {
        loop {
            let tick = self.tick(db, now(), &env).await;
            if tick.missed > 0 || !tick.dispatched.is_empty() {
                println!(
                    "[automations] {} run(s) started, {} missed",
                    tick.dispatched.len(),
                    tick.missed
                );
            }
            tokio::select! {
                () = tokio::time::sleep(INTERVAL) => {}
                () = self.wake.notified() => {}
            }
        }
    }
}
