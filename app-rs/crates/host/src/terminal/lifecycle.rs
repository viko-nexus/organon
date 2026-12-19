//! A terminal row's state, and create and dispose taken one at a time per terminal
//! (`terminal/lifecycle/lifecycle.ts`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Missing,
    Active,
    Exited,
    Disposed,
}

/// The `terminal_sessions` columns the lifecycle reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub status: String,
    pub origin_workspace_id: Option<String>,
    pub dispose_requested_at: Option<i64>,
    pub created_at: Option<i64>,
    pub custom_title: Option<String>,
}

pub fn state(row: Option<&Row>) -> State {
    match row {
        None => State::Missing,
        Some(r) if r.dispose_requested_at.is_some() || r.status == "disposed" => State::Disposed,
        Some(r) if r.status == "active" => State::Active,
        Some(_) => State::Exited,
    }
}

struct Entry {
    lock: Arc<tokio::sync::Mutex<()>>,
    workspace: Option<String>,
    users: usize,
}

/// Operations on one terminal run in the order they were asked for; on different terminals,
/// side by side.
#[derive(Default)]
pub struct Queue {
    pending: Mutex<HashMap<String, Entry>>,
}

impl Queue {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The workspace of a create still waiting or under way for a terminal with no row yet.
    pub fn workspace(&self, terminal: &str) -> Option<String> {
        self.lock().get(terminal).and_then(|e| e.workspace.clone())
    }

    pub async fn run<T>(
        &self,
        terminal: &str,
        workspace: Option<&str>,
        operation: impl Future<Output = T>,
    ) -> T {
        let lock = {
            let mut pending = self.lock();
            let entry = pending.entry(terminal.to_owned()).or_insert_with(|| Entry {
                lock: Arc::default(),
                workspace: None,
                users: 0,
            });
            entry.users += 1;
            if entry.workspace.is_none() {
                entry.workspace = workspace.map(str::to_owned);
            }
            entry.lock.clone()
        };
        // Left even when the caller stops waiting, as a promise's `finally` would be.
        let _leave = Leave {
            queue: self,
            terminal,
        };
        let _turn = lock.lock().await;
        operation.await
    }
}

struct Leave<'a> {
    queue: &'a Queue,
    terminal: &'a str,
}

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        let mut pending = self.queue.lock();
        if let Some(entry) = pending.get_mut(self.terminal) {
            entry.users -= 1;
            if entry.users == 0 {
                pending.remove(self.terminal);
            }
        }
    }
}

/// A row is taken as lost only when two passes in a row saw the same row missing from the
/// daemon (`MissingTerminalObservations`).
#[derive(Default)]
pub struct MissingObservations {
    previous: HashMap<String, Option<i64>>,
}

impl MissingObservations {
    pub fn confirm(&mut self, candidates: &HashMap<String, Row>) -> HashSet<String> {
        let confirmed = candidates
            .iter()
            .filter(|(id, row)| self.previous.get(*id) == Some(&row.created_at))
            .map(|(id, _)| id.clone())
            .collect();
        self.previous = candidates
            .iter()
            .map(|(id, row)| (id.clone(), row.created_at))
            .collect();
        confirmed
    }

    pub fn reset(&mut self) {
        self.previous.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn row(status: &str, dispose: Option<i64>) -> Row {
        Row {
            status: status.into(),
            dispose_requested_at: dispose,
            ..Row::default()
        }
    }

    #[test]
    fn a_dispose_stamp_wins_over_the_status() {
        assert_eq!(state(None), State::Missing);
        assert_eq!(state(Some(&row("active", None))), State::Active);
        assert_eq!(state(Some(&row("active", Some(1)))), State::Disposed);
        assert_eq!(state(Some(&row("disposed", None))), State::Disposed);
        assert_eq!(state(Some(&row("exited", None))), State::Exited);
    }

    #[tokio::test]
    async fn operations_on_one_terminal_take_turns_and_keep_the_first_workspace() {
        let queue = Arc::new(Queue::default());
        let order = Arc::new(Mutex::new(Vec::new()));
        let slow = {
            let (queue, order) = (queue.clone(), order.clone());
            tokio::spawn(async move {
                queue
                    .run("t1", Some("w1"), async {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        order.lock().unwrap().push("first");
                    })
                    .await;
            })
        };
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(queue.workspace("t1").as_deref(), Some("w1"));
        queue
            .run("t2", None, async { order.lock().unwrap().push("other") })
            .await;
        queue
            .run("t1", Some("w2"), async {
                order.lock().unwrap().push("second")
            })
            .await;
        slow.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["other", "first", "second"]);
        assert_eq!(queue.workspace("t1"), None);
    }

    #[tokio::test]
    async fn a_caller_that_stops_waiting_leaves_the_queue() {
        let queue = Queue::default();
        let gave_up = tokio::time::timeout(
            Duration::from_millis(10),
            queue.run("t1", Some("w1"), std::future::pending::<()>()),
        )
        .await;
        assert!(gave_up.is_err());
        assert_eq!(
            queue.workspace("t1"),
            None,
            "no workspace kept for a create that went"
        );
        assert!(queue.lock().is_empty());
    }

    #[test]
    fn a_row_is_lost_after_two_passes_with_the_same_row() {
        let mut seen = MissingObservations::default();
        let at = |created: i64| {
            HashMap::from([(
                "t1".to_owned(),
                Row {
                    created_at: Some(created),
                    ..Row::default()
                },
            )])
        };
        assert!(seen.confirm(&at(1)).is_empty());
        assert!(seen.confirm(&at(2)).is_empty(), "a new row starts again");
        assert_eq!(seen.confirm(&at(2)), HashSet::from(["t1".to_owned()]));
        seen.reset();
        assert!(seen.confirm(&at(2)).is_empty());
    }
}
