//! `runTeardown`'s hidden terminal, for workspace teardown. The rest of the terminal layer's
//! local API went with host-service, its only caller (phase 13 R6).

use serde_json::{Value, json};

use crate::terminal::CreateOptions;
use crate::terminal_layer::TerminalLayer;

pub(crate) struct Run {
    pub(crate) terminal_id: String,
    pub(crate) workspace_id: String,
    pub(crate) initial_command: String,
    pub(crate) cwd: Option<String>,
    pub(crate) timeout_ms: u64,
}

/// The output `runTeardown` keeps.
const OUTPUT_TAIL_BYTES: usize = 4096;

/// `runTeardown`'s session: a hidden terminal runs the command to its end, or is killed at
/// `timeout_ms`; the answer has its exit code and the end of its output.
pub(crate) async fn run(layer: &TerminalLayer, r: Run) -> Value {
    let mut opts = CreateOptions::new(&r.terminal_id, &r.workspace_id);
    opts.initial_command = Some(r.initial_command);
    opts.cwd = r.cwd;
    opts.listed = false;
    let session = match layer.terminals.create(opts).await {
        Ok(session) => session,
        Err(failure) => return json!(failure),
    };
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(r.timeout_ms);
    while !session.exited() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let timed_out = !session.exited();
    let output = String::from_utf8_lossy(&session.retained()).into_owned();
    let mut start = output.len().saturating_sub(OUTPUT_TAIL_BYTES);
    while !output.is_char_boundary(start) {
        start += 1;
    }
    let exit_code = session.exited().then(|| session.summary().exit_code);
    layer.terminals.dispose_and_wait(&r.terminal_id).await;
    // shortcut: the signal is not kept on the session, so a killed command reports none; add it
    // if a caller ever branches on it.
    json!({
        "exitCode": exit_code,
        "signal": null,
        "timedOut": timed_out,
        "output": &output[start..],
    })
}
