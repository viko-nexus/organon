//! `organon terminals attach` (commands/terminals/attach, lib/terminal-attach.ts).

use std::io::{IsTerminal, Read, Write};
use std::time::Duration;

use futures_util::stream::FuturesUnordered;
use futures_util::{SinkExt, StreamExt};
use organon_host_client::CliError;
use organon_host_client::target::WsEndpoint;
use organon_host_client::trpc::{Client, encode_uri_component};
use rustix::termios::{
    ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex, Termios,
    tcgetattr, tcgetwinsize, tcsetattr,
};
use serde_json::{Value, json};
use tokio::signal::unix::{SignalKind, signal};
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::agent_wait::{self, Abort, TerminalRef};
use super::panes::interpolate;
use super::sessions::form_encode;
use super::target;
use super::terminals::workspace_options;
use crate::output::Outcome;
use crate::parse::Invocation;
use crate::spec::{Cmd, Opt};
use crate::{Env, Failure};

const DETACH_KEY: char = '\x1d';
const DETACH_KEY_LABEL: &str = "Ctrl+]";
const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[H";
/// Modes the attached program may have turned on; left set, they break the user's own shell
/// after detach.
const RESTORE_SCREEN: &str = "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1004l\x1b[<u\x1b[>4;0m\x1b[?25h\x1b[0 q\x1b[?1049l";
const SSH_CONNECTION_FAILED: i32 = 255;
const COMMAND_NOT_FOUND: i32 = 127;

pub fn spec() -> Cmd {
    workspace_options(Cmd::command(
        "attach",
        "Attach this shell to a running terminal; detach with Ctrl+]",
    ))
    .opt(Opt::string("terminal").required().desc("Terminal ID to attach to"))
    .opt(Opt::string("ssh").desc(
        "Attach through SSH on this target (user@machine); runs `organon terminals attach --local` there",
    ))
}

/// `shellQuote`.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r#"'"'"'"#))
}

pub async fn attach(invocation: &Invocation<'_>, env: &Env) -> Result<Outcome, Failure> {
    let ctx = target::context(env, invocation).await?;
    let ci = env.get("CI").unwrap_or_default().to_lowercase();
    if !["", "0", "false"].contains(&ci.as_str())
        || !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
    {
        return Err(CliError::new(
            "attach needs an interactive terminal",
            Some("Scripts can use `organon terminals read` and `terminals send` instead"),
        )
        .into());
    }
    let workspace = invocation.string("workspace").unwrap_or_default();
    let terminal = invocation.string("terminal").unwrap_or_default();

    if let Some(ssh) = invocation.string("ssh").filter(|s| !s.is_empty()) {
        if invocation.string("host").is_some_and(|h| !h.is_empty())
            || invocation.boolean("local").unwrap_or(false)
        {
            return Err(
                CliError::new("--ssh cannot be combined with --host or --local", None).into(),
            );
        }
        // Not in TS: a target like `-oProxyCommand=...` would be read as an ssh option.
        if ssh.starts_with('-') {
            return Err(CliError::new(
                format!("--ssh target {ssh} cannot start with \"-\""),
                Some("Pass the target as user@machine"),
            )
            .into());
        }
        let remote = [
            "organon",
            "terminals",
            "attach",
            "--local",
            "--workspace",
            workspace,
            "--terminal",
            terminal,
        ]
        .map(shell_quote)
        .join(" ");
        // The TS runner swallows SIGINT and SIGTERM while a command runs; so does this.
        let _held = Abort::new();
        let status = tokio::process::Command::new("ssh")
            .args(["-t", "--", ssh, &remote])
            .status()
            .await
            .map_err(|e| CliError::new(e.to_string(), None))?;
        return match status.code() {
            Some(0) => Ok(Outcome::Data {
                data: Some(json!({ "terminalId": terminal, "ssh": ssh })),
                message: Some(format!("Back from {ssh}; the terminal keeps running there")),
            }),
            Some(SSH_CONNECTION_FAILED) => Err(CliError::new(
                format!("Could not connect to {ssh} over SSH"),
                Some(&format!("Check access first with: ssh {ssh}")),
            )
            .into()),
            Some(COMMAND_NOT_FOUND) => Err(CliError::new(
                format!("`organon` is not installed on {ssh}"),
                Some("The Organon app must be installed there"),
            )
            .into()),
            code => Err(CliError::new(
                format!(
                    "Attach on {ssh} failed (exit {})",
                    code.map_or("null".into(), |c| c.to_string())
                ),
                Some("See the error printed above by the remote CLI"),
            )
            .into()),
        };
    }

    let scope = target::scope(env, ctx)?;
    let (_, host) = scope.workspace(invocation, workspace).await?;
    let reference = TerminalRef {
        workspace_id: workspace,
        terminal_id: terminal,
    };
    eprintln!("Attaching to terminal {terminal}. Detach with {DETACH_KEY_LABEL}.");
    let end = attach_terminal(
        &attach_url(&host.ws, workspace, terminal),
        &host.client,
        reference,
    )
    .await;
    match end {
        End::Error(message) => Err(CliError::new(
            format!("Terminal {terminal}: {}", interpolate(Some(&message))),
            Some("List live terminals with `organon terminals list`"),
        )
        .into()),
        End::Exited(code) => Ok(Outcome::Data {
            message: Some(format!(
                "Terminal {terminal} exited with code {}",
                interpolate(Some(&code))
            )),
            data: Some(json!({ "terminalId": terminal, "reason": "exited", "exitCode": code })),
        }),
        End::Closed => Err(CliError::new(
            format!("Connection to terminal {terminal} closed unexpectedly"),
            Some("The terminal keeps running; attach again"),
        )
        .into()),
        End::Stopped => Err(CliError::new(
            format!("Stopped before attaching to terminal {terminal}"),
            None,
        )
        .into()),
        End::Detached => Ok(Outcome::Data {
            data: Some(json!({ "terminalId": terminal, "reason": "detached" })),
            message: Some(format!("Detached from terminal {terminal}")),
        }),
    }
}

/// `terminalAttachUrl`.
fn attach_url(ws: &WsEndpoint, workspace_id: &str, terminal_id: &str) -> String {
    format!(
        "{}/terminal/{}?workspaceId={}&token={}",
        ws.base_ws_url,
        encode_uri_component(terminal_id),
        form_encode(workspace_id),
        form_encode(&ws.token)
    )
}

/// `AttachEnd`.
#[derive(Debug, PartialEq)]
enum End {
    /// SIGINT or SIGTERM before the host attached (TS reports it as detached).
    Stopped,
    Detached,
    Exited(Value),
    Error(Value),
    Closed,
}

fn failed() -> End {
    End::Error(json!("Connection to the host failed"))
}

/// Raw mode on stdin and the alternate screen, undone when dropped: on every way out of the
/// attach, a panic that unwinds included.
struct RawTty {
    saved: Termios,
}

impl RawTty {
    fn enter() -> std::io::Result<Self> {
        let stdin = std::io::stdin();
        let saved = tcgetattr(&stdin)?;
        let mut raw = saved.clone();
        // libuv's UV_TTY_MODE_RAW, what `stdin.setRawMode(true)` sets.
        raw.input_modes.remove(
            InputModes::BRKINT
                | InputModes::ICRNL
                | InputModes::INPCK
                | InputModes::ISTRIP
                | InputModes::IXON,
        );
        raw.output_modes.insert(OutputModes::ONLCR);
        raw.control_modes.insert(ControlModes::CS8);
        raw.local_modes
            .remove(LocalModes::ECHO | LocalModes::ICANON | LocalModes::IEXTEN | LocalModes::ISIG);
        raw.special_codes[SpecialCodeIndex::VMIN] = 1;
        raw.special_codes[SpecialCodeIndex::VTIME] = 0;
        tcsetattr(&stdin, OptionalActions::Drain, &raw)?;
        write_out(ENTER_SCREEN.as_bytes());
        Ok(Self { saved })
    }
}

impl Drop for RawTty {
    fn drop(&mut self) {
        let _ = tcsetattr(std::io::stdin(), OptionalActions::Drain, &self.saved);
        write_out(RESTORE_SCREEN.as_bytes());
    }
}

fn write_out(bytes: &[u8]) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(bytes).and_then(|()| stdout.flush());
}

/// stdin in a thread of its own: a blocking read cannot hold up the runtime, and the thread
/// ends with the process.
fn read_stdin() -> tokio::sync::mpsc::UnboundedReceiver<Vec<u8>> {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buffer = [0; 4096];
        while let Ok(read) = stdin.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    receiver
}

/// `TextDecoder.decode(data, { stream: true })`: an incomplete UTF-8 tail waits for the next
/// chunk, and an invalid sequence becomes U+FFFD.
fn decode(pending: &mut Vec<u8>, chunk: &[u8]) -> String {
    pending.extend_from_slice(chunk);
    let mut out = String::new();
    let mut rest: &[u8] = pending;
    loop {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                rest = &[];
                break;
            }
            Err(error) => {
                let (good, bad) = rest.split_at(error.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or_default());
                match error.error_len() {
                    Some(len) => {
                        out.push('\u{FFFD}');
                        rest = &bad[len..];
                    }
                    None => {
                        rest = bad;
                        break;
                    }
                }
            }
        }
    }
    *pending = rest.to_vec();
    out
}

/// `splitAtDetach`: the input before the detach key, and whether it came.
fn split_at_detach(chunk: &str) -> (&str, bool) {
    match chunk.find(DETACH_KEY) {
        Some(index) => (&chunk[..index], true),
        None => (chunk, false),
    }
}

/// `interruptIn`: Ctrl+C anywhere in the chunk; Esc only on its own, since arrow keys start
/// with it.
fn interrupt_in(chunk: &str) -> Option<&'static str> {
    if chunk.contains('\x03') {
        Some("\x03")
    } else if chunk == "\x1b" {
        Some("\x1b")
    } else {
        None
    }
}

fn size() -> Option<Value> {
    let size = tcgetwinsize(std::io::stdout()).ok()?;
    (size.ws_col > 0 && size.ws_row > 0)
        .then(|| json!({ "type": "resize", "cols": size.ws_col, "rows": size.ws_row }))
}

/// `send`: a no-op once the socket is not open.
async fn send(sink: &mut (impl SinkExt<Message> + Unpin), message: Value) {
    let _ = sink.send(Message::text(message.to_string())).await;
}

/// `attachTerminal`.
async fn attach_terminal(url: &str, client: &Client, terminal: TerminalRef<'_>) -> End {
    let (Ok(mut int), Ok(mut term), Ok(mut winch)) = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
        signal(SignalKind::window_change()),
    ) else {
        return failed();
    };
    let connected = tokio::select! {
        connected = tokio_tungstenite::connect_async(url) => connected,
        _ = int.recv() => return End::Stopped,
        _ = term.recv() => return End::Stopped,
    };
    let Ok((socket, _)) = connected else {
        return failed();
    };
    let (mut sink, mut stream) = socket.split();
    let mut tty: Option<RawTty> = None;
    let mut input: Option<tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>> = None;
    let mut pending = Vec::new();
    let mut clears = FuturesUnordered::new();
    let end = loop {
        tokio::select! {
            message = stream.next() => match message {
                None | Some(Ok(Message::Close(_))) => break End::Closed,
                // A host that goes away without a close frame: the socket's `close` event.
                Some(Err(
                    WsError::ConnectionClosed
                    | WsError::AlreadyClosed
                    | WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake),
                )) => break End::Closed,
                Some(Err(_)) => break failed(),
                Some(Ok(Message::Binary(bytes))) => write_out(&bytes),
                Some(Ok(Message::Text(text))) => {
                    let Ok(message) = serde_json::from_str::<Value>(&text) else { continue };
                    match message.get("type").and_then(Value::as_str) {
                        Some("attached") if tty.is_none() => {
                            match RawTty::enter() {
                                Ok(raw) => tty = Some(raw),
                                Err(error) => break End::Error(json!(error.to_string())),
                            }
                            input = Some(read_stdin());
                            if let Some(size) = size() {
                                send(&mut sink, size).await;
                            }
                            send(&mut sink, json!({ "type": "focus", "focused": true })).await;
                        }
                        Some("ping") => send(&mut sink, json!({ "type": "pong" })).await,
                        Some("exit") if message.get("exitCode").is_some() => {
                            break End::Exited(message["exitCode"].clone());
                        }
                        Some("error") if message.get("message").is_some() => {
                            break End::Error(message["message"].clone());
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
            },
            chunk = async { input.as_mut()?.recv().await }, if input.is_some() => {
                let Some(chunk) = chunk else {
                    input = None;
                    continue;
                };
                let text = decode(&mut pending, &chunk);
                let (typed, detach) = split_at_detach(&text);
                if !typed.is_empty() {
                    send(&mut sink, json!({ "type": "input", "data": typed })).await;
                    if let Some(interrupt) = interrupt_in(typed) {
                        // Fire and forget, as in TS: a failed clear does not end the attach.
                        clears.push(async move {
                            let sent = [interrupt.to_owned()];
                            let _ = agent_wait::clear_after_interrupt(client, terminal, &sent).await;
                        });
                    }
                }
                if detach {
                    break End::Detached;
                }
            },
            _ = winch.recv(), if tty.is_some() => {
                if let Some(size) = size() {
                    send(&mut sink, size).await;
                }
            }
            _ = clears.next(), if !clears.is_empty() => {}
            _ = int.recv() => break End::Detached,
            _ = term.recv() => break End::Detached,
        }
    };
    drop(tty);
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_decoded_across_chunks_and_split_at_the_detach_key() {
        let mut pending = Vec::new();
        let euro = "€".as_bytes();
        assert_eq!(decode(&mut pending, &euro[..2]), "");
        assert_eq!(decode(&mut pending, &[euro[2], b'a']), "€a");
        assert_eq!(decode(&mut pending, b"\xffb"), "\u{FFFD}b");
        assert!(pending.is_empty());
        assert_eq!(split_at_detach("ab\x1dcd"), ("ab", true));
        assert_eq!(split_at_detach("ab"), ("ab", false));
        assert_eq!(interrupt_in("x\x03"), Some("\x03"));
        assert_eq!(interrupt_in("\x1b"), Some("\x1b"));
        assert_eq!(interrupt_in("\x1b[A"), None);
        assert_eq!(shell_quote("it's"), r#"'it'"'"'s'"#);
    }

    #[test]
    fn the_attach_url_is_encoded_as_in_ts() {
        let ws = WsEndpoint {
            base_ws_url: "ws://127.0.0.1:5123".into(),
            token: "a b+c".into(),
        };
        assert_eq!(
            attach_url(&ws, "w 1", "t/1"),
            "ws://127.0.0.1:5123/terminal/t%2F1?workspaceId=w+1&token=a+b%2Bc"
        );
    }
}
