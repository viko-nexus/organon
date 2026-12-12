//! Minimal ACP JSON-RPC client spike over stdio (Phase 20, step 1).
//!
//! Usage:
//!   cargo run --example acp_spike -- --cwd /private/tmp/acp-spike --prompt "Reply with the word OK only." -- agy acp

use std::collections::HashMap;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};

const DEFAULT_PROMPT: &str = "Reply with the word OK only.";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

struct CliArgs {
    cwd: String,
    prompt: String,
    protocol_version: u64,
    command: String,
    args: Vec<String>,
}

fn parse_args() -> Result<CliArgs> {
    let mut cwd = std::env::current_dir()?.to_string_lossy().into_owned();
    let mut prompt = DEFAULT_PROMPT.to_string();
    let mut protocol_version = 2_u64;
    let mut rest = Vec::new();
    let mut after_sep = false;

    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        if after_sep {
            rest.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => after_sep = true,
            "--cwd" => {
                cwd = iter.next().context("--cwd requires a value")?;
            }
            "--prompt" => {
                prompt = iter.next().context("--prompt requires a value")?;
            }
            "--protocol-version" => {
                protocol_version = iter
                    .next()
                    .context("--protocol-version requires a value")?
                    .parse()
                    .context("--protocol-version must be an integer")?;
            }
            _ => rest.push(arg),
        }
    }

    let (command, args) = rest
        .split_first()
        .context("usage: acp_spike [--cwd DIR] [--prompt TEXT] [--protocol-version N] -- <cmd> [args...]")?;

    Ok(CliArgs {
        cwd,
        prompt,
        protocol_version,
        command: command.clone(),
        args: args.to_vec(),
    })
}

struct TurnState {
    updates: usize,
    text: String,
    idle_tx: Option<oneshot::Sender<Option<String>>>,
}

struct RpcClient {
    stdin: Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>,
    next_id: Mutex<u64>,
}

impl RpcClient {
    fn new(stdin: ChildStdin) -> Self {
        Self {
            stdin: Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next_id: Mutex::new(1),
        }
    }

    async fn write_frame(&self, frame: &Value) -> Result<()> {
        let mut line = serde_json::to_string(frame)?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await?;
        Ok(())
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = {
            let mut next = self.next_id.lock().await;
            let id = *next;
            *next += 1;
            id
        };
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);

        if let Err(err) = self
            .write_frame(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            }))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(err);
        }

        tokio::time::timeout(REQUEST_TIMEOUT, rx)
            .await
            .with_context(|| format!("{method}: timed out after {REQUEST_TIMEOUT:?}"))?
            .with_context(|| format!("{method}: reader dropped"))?
    }

    async fn respond(&self, id: &Value, result: Value) -> Result<()> {
        self.write_frame(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }))
        .await
    }

    async fn respond_error(&self, id: &Value, code: i64, message: &str) -> Result<()> {
        self.write_frame(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        }))
        .await
    }

    async fn fail_all(&self, reason: &str) {
        let mut pending = self.pending.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(anyhow::anyhow!("{reason}")));
        }
    }
}

fn extract_chunk_text(update: &Value) -> Option<&str> {
    let kind = update.get("sessionUpdate")?.as_str()?;
    match kind {
        "agent_message_chunk" => {
            let content = update.get("content")?;
            if content.get("type").and_then(Value::as_str) == Some("text") {
                content.get("text").and_then(Value::as_str)
            } else {
                None
            }
        }
        _ => None,
    }
}

async fn handle_frame(
    client: &RpcClient,
    turn: &Mutex<TurnState>,
    line: &str,
) -> Result<()> {
    let frame: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[spike stderr] unparseable frame ({err}): {line}");
            return Ok(());
        }
    };

    let method = frame.get("method").and_then(Value::as_str);
    let id = frame.get("id");

    match (method, id) {
        // Server request (expects a response).
        (Some(method), Some(req_id)) => {
            if method == "session/request_permission" {
                client
                    .respond(req_id, json!({ "outcome": { "outcome": "cancelled" } }))
                    .await?;
            } else {
                client
                    .respond_error(req_id, -32601, &format!("unsupported: {method}"))
                    .await?;
            }
        }
        // Notification.
        (Some(method), None) => {
            if method == "session/update"
                && let Some(update) = frame.get("params").and_then(|p| p.get("update"))
            {
                let mut state = turn.lock().await;
                state.updates += 1;
                if let Some(chunk) = extract_chunk_text(update) {
                    state.text.push_str(chunk);
                }
                if update.get("sessionUpdate").and_then(Value::as_str) == Some("state_update")
                    && update.get("state").and_then(Value::as_str) == Some("idle")
                    && let Some(tx) = state.idle_tx.take()
                {
                    let stop_reason = update
                        .get("stopReason")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let _ = tx.send(stop_reason);
                }
            }
        }
        // Response to one of our requests.
        (None, Some(resp_id)) => {
            if let Some(num_id) = resp_id.as_u64()
                && let Some(tx) = client.pending.lock().await.remove(&num_id)
            {
                if let Some(err) = frame.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown rpc error");
                    let _ = tx.send(Err(anyhow::anyhow!("{msg}")));
                } else {
                    let result = frame.get("result").cloned().unwrap_or(Value::Null);
                    let _ = tx.send(Ok(result));
                }
            }
        }
        (None, None) => {}
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let cli = parse_args()?;
    let started = Instant::now();

    let mut cmd = Command::new(&cli.command);
    cmd.args(&cli.args)
        .current_dir(&cli.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn {}", cli.command))?;

    let stdin = child.stdin.take().context("missing child stdin")?;
    let stdout = child.stdout.take().context("missing child stdout")?;
    let stderr = child.stderr.take().context("missing child stderr")?;

    let client = std::sync::Arc::new(RpcClient::new(stdin));
    let turn = std::sync::Arc::new(Mutex::new(TurnState {
        updates: 0,
        text: String::new(),
        idle_tx: None,
    }));

    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut collected = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.trim().is_empty() {
                collected.push_str(&line);
                collected.push('\n');
            }
        }
        collected
    });

    let reader_client = client.clone();
    let reader_turn = turn.clone();
    let reader_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() {
                continue;
            }
            if let Err(err) = handle_frame(&reader_client, &reader_turn, &line).await {
                eprintln!("[spike] frame error: {err}");
            }
        }
        reader_client.fail_all("agent stdout closed").await;
    });

    let init_res = client
        .request(
            "initialize",
            json!({
                "protocolVersion": cli.protocol_version,
                "info": { "name": "organon-spike", "version": "0.1.0" },
                "capabilities": { "elicitation": { "form": {} } },
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                    "elicitation": { "form": {} }
                }
            }),
        )
        .await
        .context("initialize failed")?;

    let negotiated_version = init_res
        .get("protocolVersion")
        .and_then(Value::as_u64)
        .unwrap_or(cli.protocol_version);
    let agent_name = init_res
        .get("agentInfo")
        .or_else(|| init_res.get("info"))
        .and_then(|v| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");

    let session_res = client
        .request(
            "session/new",
            json!({
                "cwd": cli.cwd,
                "mcpServers": []
            }),
        )
        .await
        .context("session/new failed")?;

    let session_id = session_res
        .get("sessionId")
        .and_then(Value::as_str)
        .context("session/new missing sessionId")?
        .to_string();

    let (idle_tx, idle_rx) = oneshot::channel();
    turn.lock().await.idle_tx = Some(idle_tx);

    let prompt_res = client
        .request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": cli.prompt }]
            }),
        )
        .await
        .context("session/prompt failed")?;

    let stop_reason = if let Some(reason) = prompt_res.get("stopReason").and_then(Value::as_str) {
        reason.to_string()
    } else if negotiated_version >= 2 && prompt_res.get("messageId").is_some() {
        tokio::time::timeout(REQUEST_TIMEOUT, idle_rx)
            .await
            .context("timed out waiting for v2 state_update idle")?
            .context("idle channel dropped")?
            .unwrap_or_else(|| "end_turn".to_string())
    } else {
        bail!("unexpected session/prompt response: {prompt_res}");
    };

    drop(client);
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    let _ = child.kill().await;
    let _ = reader_task.await;
    let stderr_out = stderr_task.await.unwrap_or_default();

    let elapsed = started.elapsed();
    let final_turn = turn.lock().await;
    println!("agent={agent_name} protocol=v{negotiated_version} session_id={session_id}");
    println!(
        "stop_reason={stop_reason} updates={} elapsed_ms={}",
        final_turn.updates,
        elapsed.as_millis()
    );
    println!("reply={:?}", final_turn.text.trim());
    if !stderr_out.is_empty() {
        println!("stderr_lines={}", stderr_out.lines().count());
    }
    Ok(())
}
