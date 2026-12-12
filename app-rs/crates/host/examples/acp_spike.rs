//! Minimal ACP JSON-RPC client spike over stdio (Phase 20, step 1).
//!
//! Usage:
//!   cargo run --example acp_spike -- --cwd /private/tmp/acp-spike --prompt "Reply with the word OK only." -- agy acp

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use organon_next_host::acp_stdio::AcpStdio;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::broadcast::error::TryRecvError;

const DEFAULT_PROMPT: &str = "Reply with the word OK only.";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

struct CliArgs {
    cwd: String,
    prompts: Vec<String>,
    protocol_version: u64,
    command: String,
    args: Vec<String>,
}

fn parse_args() -> Result<CliArgs> {
    let mut cwd = std::env::current_dir()?.to_string_lossy().into_owned();
    let mut prompts = Vec::new();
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
                prompts.push(iter.next().context("--prompt requires a value")?);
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

    let (command, args) = rest.split_first().context(
        "usage: acp_spike [--cwd DIR] [--prompt TEXT] [--protocol-version N] -- <cmd> [args...]",
    )?;

    Ok(CliArgs {
        cwd,
        prompts: if prompts.is_empty() {
            vec![DEFAULT_PROMPT.into()]
        } else {
            prompts
        },
        protocol_version,
        command: command.clone(),
        args: args.to_vec(),
    })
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let cli = parse_args()?;
    let started = Instant::now();

    let mut command = Command::new(&cli.command);
    command.args(&cli.args).current_dir(&cli.cwd);
    let mut client = AcpStdio::spawn(&mut command)?;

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
            REQUEST_TIMEOUT,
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
            REQUEST_TIMEOUT,
        )
        .await
        .context("session/new failed")?;

    let session_id = session_res
        .get("sessionId")
        .and_then(Value::as_str)
        .context("session/new missing sessionId")?
        .to_string();

    for prompt in cli.prompts {
        let mut notifications = client.subscribe();
        let request = client.request(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": prompt }] }),
            REQUEST_TIMEOUT,
        );
        tokio::pin!(request);
        let mut reply = String::new();
        let mut updates = 0;
        let mut idle = None;
        let mut consume = |frame: &Value| {
            let params = &frame["params"];
            if frame["method"] != "session/update" || params["sessionId"] != session_id {
                return None;
            }
            let update = &params["update"];
            updates += 1;
            if let Some(chunk) = extract_chunk_text(update) {
                reply.push_str(chunk);
            }
            (update["sessionUpdate"] == "state_update" && update["state"] == "idle").then(|| {
                update["stopReason"]
                    .as_str()
                    .unwrap_or("end_turn")
                    .to_owned()
            })
        };
        let response = loop {
            tokio::select! {
                result = &mut request => break result.context("session/prompt failed")?,
                event = notifications.recv() => {
                    let event = event.context("ACP update stream lost an event")?;
                    idle = consume(&event).or(idle);
                }
            }
        };
        loop {
            match notifications.try_recv() {
                Ok(frame) => idle = consume(&frame).or(idle),
                Err(TryRecvError::Empty) => break,
                Err(error) => return Err(error).context("ACP update stream lost an event"),
            }
        }
        let reason = if let Some(reason) = response["stopReason"].as_str() {
            reason.to_owned()
        } else if negotiated_version >= 2 && response.get("messageId").is_some() {
            tokio::time::timeout(REQUEST_TIMEOUT, async {
                while idle.is_none() {
                    let frame = notifications.recv().await?;
                    idle = consume(&frame);
                }
                idle.take().context("ACP turn has no stop reason")
            })
            .await
            .context("waiting for ACP v2 idle")??
        } else {
            bail!("unexpected session/prompt response");
        };
        println!("agent={agent_name} protocol=v{negotiated_version}");
        println!(
            "stop_reason={reason} updates={updates} elapsed_ms={}",
            started.elapsed().as_millis()
        );
        println!("reply={:?}", reply.trim());
    }
    client.close().await?;
    Ok(())
}
