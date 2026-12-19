//! After the daemon connection is lost (`daemon-loss-sweep.ts`): an upgrade hands the sessions
//! to a successor and a blip leaves them with the same daemon, so only the bindings whose
//! session no live daemon owns are marked ended; when no daemon answers at all, every one is.

use super::{Store, now, persistence};
use futures_util::future::BoxFuture;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub const ATTEMPTS: usize = 5;
pub const DELAY: Duration = Duration::from_secs(2);

/// `sweepAgentBindingsAfterDaemonLoss`. `alive` lists the sessions a live daemon owns, or none
/// when no daemon answers.
pub async fn after_daemon_loss(
    store: &Store,
    terminals: &[String],
    alive: impl Fn() -> BoxFuture<'static, Option<HashSet<String>>>,
    attempts: usize,
    delay: Duration,
) {
    if terminals.is_empty() {
        return;
    }
    // The session each binding named when the daemon went: a terminal respawned meanwhile
    // starts a new one, which this late pass must leave alone. One with no session id is
    // never a resume candidate, so it is not marked.
    let mut expected = HashMap::new();
    for terminal in terminals {
        match store.db(|c| persistence::session_id(c, terminal)) {
            Ok(Some(session)) => {
                expected.insert(terminal.clone(), session);
            }
            Ok(None) => {}
            Err(error) => eprintln!(
                "[terminal-agents] failed to snapshot binding for {terminal}; leaving it untouched: {error}"
            ),
        }
    }
    let mut owned = None;
    for _ in 0..attempts {
        tokio::time::sleep(delay).await;
        owned = alive().await;
        if owned.is_some() {
            break;
        }
    }
    if owned.is_none() {
        eprintln!(
            "[terminal-agents] no daemon answered after {attempts} probes; marking {} agent binding(s) ended",
            terminals.len()
        );
    }
    for terminal in terminals {
        if owned.as_ref().is_some_and(|o| o.contains(terminal)) {
            continue;
        }
        let Some(session) = expected.get(terminal) else {
            continue;
        };
        let result = store.db(|c| {
            if persistence::session_id(c, terminal)?.as_ref() != Some(session) {
                return Ok(());
            }
            persistence::mark_ended(c, terminal, "terminal-exited", now()).map(|_| ())
        });
        if let Err(error) = result {
            eprintln!(
                "[terminal-agents] failed to mark agent binding ended for {terminal}: {error}"
            );
        }
    }
}
