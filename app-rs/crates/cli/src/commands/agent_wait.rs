//! Waiting on a terminal or the agent in it: lib/agent-wait.ts, lib/agent-binding.ts and
//! lib/terminal-keys.ts of the TS CLI.

use std::time::{Duration, Instant};

use organon_host_client::CliError;
use organon_host_client::trpc::Client;
use serde_json::{Value, json};
use tokio::signal::unix::{Signal, SignalKind, signal};

use super::agents::run_state;
use super::target::{field, text};
use crate::Failure;
use crate::output::truthy;

/// `POLL_INTERVAL_MS`.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// `PROMPT_STALL_MS`: a prompt with no hook event this long after the send was not picked up.
const PROMPT_STALL: Duration = Duration::from_secs(10);

/// `AGENT_WAIT_TARGETS`.
pub const WAIT_TARGETS: &[&str] = &["settled", "idle", "blocked", "working"];

/// SIGINT and SIGTERM, which the TS runner turns into its abort signal: a wait they stop fails
/// with "Stopped waiting" instead of the process dying.
pub struct Abort {
    signals: Option<(Signal, Signal)>,
    aborted: bool,
}

impl Abort {
    pub fn new() -> Self {
        let signals = signal(SignalKind::interrupt())
            .and_then(|int| Ok((int, signal(SignalKind::terminate())?)))
            .ok();
        Self {
            signals,
            aborted: false,
        }
    }

    /// `future`, unless the deadline passes or a signal comes first (`sleepUnlessAborted`, and
    /// a host call that hangs cannot outlast `--timeout` or Ctrl+C).
    async fn race<T>(
        &mut self,
        future: impl Future<Output = T>,
        deadline: Option<Instant>,
    ) -> Raced<T> {
        let until = async {
            match deadline {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        let Some((int, term)) = &mut self.signals else {
            return tokio::select! {
                value = future => Raced::Done(value),
                _ = until => Raced::Deadline,
            };
        };
        tokio::select! {
            value = future => Raced::Done(value),
            _ = until => Raced::Deadline,
            _ = int.recv() => { self.aborted = true; Raced::Aborted }
            _ = term.recv() => { self.aborted = true; Raced::Aborted }
        }
    }
}

enum Raced<T> {
    Done(T),
    Deadline,
    Aborted,
}

fn stopped() -> Failure {
    CliError::new("Stopped waiting", None).into()
}

/// `pollUntil`: reads until `done` or the deadline; the value last read and whether it timed out.
/// A read the deadline cuts short gives the value before it.
pub async fn poll_until<T>(
    abort: &mut Abort,
    mut read: impl AsyncFnMut() -> Result<T, Failure>,
    done: impl Fn(&T) -> bool,
    timeout: Duration,
    interval: Duration,
) -> Result<(T, bool), Failure> {
    // `None`: a timeout too large for a deadline never ends the wait.
    let deadline = Instant::now().checked_add(timeout);
    let mut last = None;
    loop {
        if abort.aborted {
            return Err(stopped());
        }
        let value = match abort.race(read(), deadline).await {
            Raced::Done(value) => value?,
            Raced::Aborted => return Err(stopped()),
            Raced::Deadline => {
                return last.map(|value| (value, true)).ok_or_else(|| {
                    CliError::new(
                        "The host did not answer before the timeout",
                        Some("Check it with `organon status`"),
                    )
                    .into()
                });
            }
        };
        if done(&value) {
            return Ok((value, false));
        }
        let now = Instant::now();
        let pause = match deadline {
            Some(at) if now >= at => return Ok((value, true)),
            Some(at) => interval.min(at - now),
            None => interval,
        };
        last = Some(value);
        abort.race(tokio::time::sleep(pause), None).await;
    }
}

/// `--timeout` seconds.
pub fn seconds(value: f64) -> Duration {
    Duration::try_from_secs_f64(value).unwrap_or(Duration::MAX)
}

/// The terminal an agent runs in.
#[derive(Clone, Copy)]
pub struct TerminalRef<'a> {
    pub workspace_id: &'a str,
    pub terminal_id: &'a str,
}

impl TerminalRef<'_> {
    pub fn input(&self) -> Value {
        json!({ "workspaceId": self.workspace_id, "terminalId": self.terminal_id })
    }
}

/// `AgentObservation`: no binding on a live terminal means the agent has not started yet.
#[derive(Clone, Debug)]
pub struct Observation {
    pub binding: Option<Value>,
    pub terminal_alive: bool,
}

impl Observation {
    fn last_event_at(&self) -> Option<f64> {
        self.binding.as_ref().map(|b| {
            b.get("lastEventAt")
                .and_then(Value::as_f64)
                .unwrap_or(f64::NAN)
        })
    }

    pub fn last_event_type(&self) -> Option<&Value> {
        self.binding
            .as_ref()
            .and_then(|b| field(b, "lastEventType"))
    }

    /// `agentWaitState`.
    pub fn state(&self) -> &'static str {
        match &self.binding {
            None if self.terminal_alive => "starting",
            None => "exited",
            Some(binding) => run_state(text(binding, "lastEventType").unwrap_or("undefined")),
        }
    }

    /// `agentWaitSatisfied`: with `after`, only an event newer than that counts.
    fn satisfied(&self, until: &str, after: Option<f64>) -> bool {
        if !state_matches(self.state(), until) {
            return false;
        }
        match (after, self.last_event_at()) {
            (Some(after), Some(at)) => at > after,
            _ => true,
        }
    }

    /// `agentReactedSince`: a newer hook event, or it exited.
    fn reacted_since(&self, after: f64) -> bool {
        match self.last_event_at() {
            None => !self.terminal_alive,
            Some(at) => at > after,
        }
    }
}

/// `agentStateMatches`.
fn state_matches(state: &str, until: &str) -> bool {
    match until {
        "settled" => state != "working" && state != "starting",
        "idle" => state == "idle" || state == "exited",
        "blocked" => state == "blocked",
        "working" => state == "working",
        _ => false,
    }
}

/// `observeAgent`.
pub async fn observe(client: &Client, terminal: TerminalRef<'_>) -> Result<Observation, Failure> {
    let input = json!({ "workspaceId": terminal.workspace_id });
    let bindings = client
        .query("terminalAgents.listByWorkspace", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let binding = bindings.as_array().and_then(|rows| {
        rows.iter()
            .find(|row| text(row, "terminalId") == Some(terminal.terminal_id))
    });
    if let Some(binding) = binding {
        return Ok(Observation {
            binding: Some(binding.clone()),
            terminal_alive: true,
        });
    }
    // An ended binding stays until the next agent's first hook, so it only means "exited" while
    // nothing runs in the shell. A host before `terminalAgents.get` cannot say.
    let input = terminal.input();
    let ended = match client.query("terminalAgents.get", Some(&input), None).await {
        Ok(Some(row)) => field(&row, "endedAt").is_some(),
        _ => false,
    } && !match client
        .query("terminal.hasRunningProcess", Some(&input), None)
        .await
    {
        Ok(Some(result)) => truthy(result.get("running")),
        _ => false,
    };
    if ended {
        return Ok(Observation {
            binding: None,
            terminal_alive: false,
        });
    }
    let input = json!({ "workspaceId": terminal.workspace_id });
    let sessions = client
        .query("terminal.list", Some(&input), None)
        .await?
        .unwrap_or(Value::Null);
    let alive = sessions["sessions"].as_array().is_some_and(|rows| {
        rows.iter().any(|s| {
            text(s, "terminalId") == Some(terminal.terminal_id) && !truthy(s.get("exited"))
        })
    });
    Ok(Observation {
        binding: None,
        terminal_alive: alive,
    })
}

pub struct Waited {
    pub observation: Observation,
    pub timed_out: bool,
    pub stalled: bool,
}

/// `waitForAgent`: with `after`, a first 10 s for the agent to react at all (`stalled` if not).
pub async fn wait_for_agent(
    abort: &mut Abort,
    client: &Client,
    terminal: TerminalRef<'_>,
    until: &str,
    timeout: Duration,
    after: Option<f64>,
) -> Result<Waited, Failure> {
    let start = Instant::now();
    let mut saw_agent = after.is_some();
    // `withAgentExit`: once a wait has seen an agent, its binding going away means it exited.
    let mut read = async || {
        let observation = observe(client, terminal).await?;
        let tracked = if saw_agent && observation.binding.is_none() {
            Observation {
                binding: None,
                terminal_alive: false,
            }
        } else {
            observation.clone()
        };
        if observation.binding.is_some() {
            saw_agent = true;
        }
        Ok(tracked)
    };
    if let Some(after) = after
        && timeout > PROMPT_STALL
    {
        let (observation, timed_out) = poll_until(
            abort,
            &mut read,
            |o: &Observation| o.reacted_since(after),
            PROMPT_STALL,
            POLL_INTERVAL,
        )
        .await?;
        if timed_out {
            return Ok(Waited {
                observation,
                timed_out: false,
                stalled: true,
            });
        }
    }
    let (observation, timed_out) = poll_until(
        abort,
        &mut read,
        |o: &Observation| o.satisfied(until, after) || o.state() == "exited",
        timeout.saturating_sub(start.elapsed()),
        POLL_INTERVAL,
    )
    .await?;
    Ok(Waited {
        observation,
        timed_out,
        stalled: false,
    })
}

/// `INTERRUPT_KEYS`.
pub fn is_interrupt(bytes: &str) -> bool {
    bytes == "\x1b" || bytes == "\x03"
}

/// `clearAgentStatusAfterInterrupt`: agents fire no Stop hook when Esc or Ctrl+C interrupts a
/// turn, so the binding would stay "working". The desktop clears it the same way.
pub async fn clear_after_interrupt(
    client: &Client,
    terminal: TerminalRef<'_>,
    sent: &[String],
) -> Result<(), Failure> {
    if !sent.iter().any(|bytes| is_interrupt(bytes)) {
        return Ok(());
    }
    let state = observe(client, terminal).await?.state();
    if state != "working" && state != "blocked" {
        return Ok(());
    }
    client
        .mutation(
            "terminalAgents.clearWorkspaceStatuses",
            Some(&terminal.input()),
            None,
        )
        .await?;
    Ok(())
}

/// `NAMED_KEYS`, in the TS object's order (the hint lists them).
const NAMED_KEYS: &[(&str, &str)] = &[
    ("esc", "\x1b"),
    ("escape", "\x1b"),
    ("enter", "\r"),
    ("return", "\r"),
    ("tab", "\t"),
    ("shift+tab", "\x1b[Z"),
    ("backspace", "\x7f"),
    ("space", " "),
    ("comma", ","),
    ("up", "\x1b[A"),
    ("down", "\x1b[B"),
    ("right", "\x1b[C"),
    ("left", "\x1b[D"),
    ("home", "\x1b[H"),
    ("end", "\x1b[F"),
    ("pageup", "\x1b[5~"),
    ("pagedown", "\x1b[6~"),
    ("delete", "\x1b[3~"),
    ("f1", "\x1bOP"),
    ("f2", "\x1bOQ"),
    ("f3", "\x1bOR"),
    ("f4", "\x1bOS"),
    ("f5", "\x1b[15~"),
    ("f6", "\x1b[17~"),
    ("f7", "\x1b[18~"),
    ("f8", "\x1b[19~"),
    ("f9", "\x1b[20~"),
    ("f10", "\x1b[21~"),
    ("f11", "\x1b[23~"),
    ("f12", "\x1b[24~"),
];

/// `parseTerminalKeys`.
pub fn parse_keys(spec: &str) -> Result<Vec<String>, CliError> {
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Err(CliError::new(
            "No keys given",
            Some("Example: --keys esc or --keys ctrl+c"),
        ));
    }
    names.into_iter().map(key_bytes).collect()
}

fn key_bytes(key: &str) -> Result<String, CliError> {
    if key.chars().count() == 1 {
        return Ok(key.to_owned());
    }
    let lower = key.to_lowercase();
    let name = if let Some(rest) = lower.strip_prefix("c-") {
        format!("ctrl+{rest}")
    } else if let Some(rest) = lower.strip_prefix("m-") {
        format!("alt+{rest}")
    } else {
        lower
    };
    if let Some((_, bytes)) = NAMED_KEYS.iter().find(|(n, _)| *n == name) {
        return Ok((*bytes).to_owned());
    }
    if let Some(letter) = name.strip_prefix("ctrl+")
        && let [byte @ b'a'..=b'z'] = letter.as_bytes()
    {
        return Ok(char::from(byte - 96).to_string());
    }
    if let Some(rest) = name.strip_prefix("alt+").filter(|r| !r.is_empty()) {
        return Ok(format!("\x1b{}", key_bytes(rest)?));
    }
    let names: Vec<&str> = NAMED_KEYS.iter().map(|(n, _)| *n).collect();
    Err(CliError::new(
        format!("Unknown key: {key}"),
        Some(&format!(
            "Use a single character, ctrl+<letter>, alt+<key>, or one of: {}",
            names.join(", ")
        )),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_as_the_ts_cli_reads_them() {
        assert_eq!(
            parse_keys(" esc, ctrl+c ,C-d,M-x,alt+enter,Q,shift+tab").unwrap(),
            ["\x1b", "\x03", "\x04", "\x1bx", "\x1b\r", "Q", "\x1b[Z"]
        );
        assert_eq!(parse_keys(" , ").unwrap_err().message, "No keys given");
        let unknown = parse_keys("ctrl+1").unwrap_err();
        assert_eq!(unknown.message, "Unknown key: ctrl+1");
        assert!(unknown.hint.unwrap().ends_with("f11, f12"));
        assert_eq!(parse_keys("é").unwrap(), ["é"]);
    }

    #[test]
    fn states_as_the_ts_cli_reads_them() {
        let bound = |event: &str, at: f64| Observation {
            binding: Some(json!({ "lastEventType": event, "lastEventAt": at })),
            terminal_alive: true,
        };
        let none = |alive| Observation {
            binding: None,
            terminal_alive: alive,
        };
        assert_eq!(none(true).state(), "starting");
        assert_eq!(none(false).state(), "exited");
        assert!(!bound("Start", 5.0).satisfied("settled", None));
        assert!(bound("Stop", 5.0).satisfied("settled", None));
        assert!(!bound("Stop", 5.0).satisfied("settled", Some(5.0)));
        assert!(none(false).satisfied("idle", Some(5.0)));
        assert!(bound("Stop", 6.0).reacted_since(5.0));
        assert!(!none(true).reacted_since(5.0));
    }
}
