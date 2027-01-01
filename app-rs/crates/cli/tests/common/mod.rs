//! The golden rig for the built binary. The goldens in `tests/golden`, `host.json` included, are
//! frozen since the TS CLI that wrote them was removed (step 30-11); edit them by hand, on purpose.
//! One stub serves `host.json`'s canned answers (the local API under `/api/trpc/`, the host under
//! `/trpc/`) and records every call with its input; the binary runs in a throwaway HOME with a host
//! manifest, with the golden environment and normalisation.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

pub const ORG: &str = "00000000-0000-4000-8000-000000000001";
pub const WORKSPACE: &str = "00000000-0000-4000-8000-000000000004";

pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

pub fn golden(name: &str) -> String {
    std::fs::read_to_string(golden_dir().join(name)).unwrap()
}

pub type Unknown = Arc<Mutex<BTreeSet<String>>>;

/// One call the stub saw: `localApi` or `host`, the procedure, and its superjson `json` input
/// (`"<undefined>"` for no input).
pub type Call = (String, String, Value);
type Calls = Arc<Mutex<Vec<Call>>>;

/// The `{"0": {...}, "1": {...}}` of a batch, from the `?input=` query or the POST body.
fn batch_inputs(query: Option<&str>, body: &str) -> Value {
    let raw = query
        .into_iter()
        .flat_map(|q| q.split('&'))
        .find_map(|p| p.strip_prefix("input="))
        .map(percent_decode)
        .unwrap_or_else(|| body.to_owned());
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

fn input_of(entry: &Value) -> Value {
    if entry.pointer("/meta/values") == Some(&json!(["undefined"])) {
        return json!("<undefined>");
    }
    entry.get("json").cloned().unwrap_or(Value::Null)
}

/// `serveFixtureHost`: batch answers from `answers`, `NOT_FOUND` (recorded) for the rest, worded
/// as the Rust host words it.
fn serve(answers: Value, unknown: Unknown, calls: Calls) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let ws_calls = calls.clone();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let answer = move |uri: axum::http::Uri, body: String| {
                let (answers, unknown, calls) = (answers.clone(), unknown.clone(), calls.clone());
                async move {
                    let (table, rest) = match uri.path() {
                        p if p.starts_with("/api/trpc/") => ("localApi", &p[10..]),
                        p if p.starts_with("/trpc/") => ("host", &p[6..]),
                        _ => return (axum::http::StatusCode::NOT_FOUND, String::new()),
                    };
                    let paths = percent_decode(rest);
                    let inputs = batch_inputs(uri.query(), &body);
                    let results: Vec<Value> = paths
                        .split(',')
                        .enumerate()
                        .map(|(i, path)| {
                            calls.lock().unwrap().push((
                                table.to_owned(),
                                path.to_owned(),
                                input_of(&inputs[i.to_string()]),
                            ));
                            match answers[table].get(path) {
                                // `{"<error>": shape}` answers with that tRPC error.
                                Some(data) if data.get("<error>").is_some() => {
                                    json!({ "error": data["<error>"] })
                                }
                                Some(data) => json!({ "result": { "data": data } }),
                                None => {
                                    unknown.lock().unwrap().insert(format!("{table} {path}"));
                                    json!({ "error": { "json": {
                                        "message": format!("No procedure found on path \"{path}\""),
                                        "code": -32004,
                                        "data": { "code": "NOT_FOUND", "httpStatus": 404, "path": path },
                                    } } })
                                }
                            }
                        })
                        .collect();
                    // An answer of "<hang>" accepts the call and never replies.
                    if results.iter().any(|r| r["result"]["data"] == "<hang>") {
                        std::future::pending::<()>().await;
                    }
                    let batch = uri.query().is_some_and(|q| q.split('&').any(|p| p.starts_with("batch=")));
                    let body = if batch { json!(results) } else { results[0].clone() };
                    (axum::http::StatusCode::OK, body.to_string())
                }
            };
            let terminal = move |upgrade: axum::extract::ws::WebSocketUpgrade,
                                 axum::extract::Path(id): axum::extract::Path<String>,
                                 uri: axum::http::Uri| {
                let calls = ws_calls.clone();
                async move {
                    // `term-hang` never finishes the handshake.
                    if id == "term-hang" {
                        std::future::pending::<()>().await;
                    }
                    upgrade.on_upgrade(move |socket| fake_terminal(socket, id, uri, calls))
                }
            };
            let app = axum::Router::new()
                .route("/terminal/{id}", axum::routing::get(terminal))
                .fallback(answer);
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    url
}

/// The host's `/terminal/<id>` socket, scripted: `term-gone` is refused; any other terminal is
/// attached, pinged and greeted with `hello`, then echoes input and resizes back as output.
/// Input `q` makes it exit with code 3, `close` closes the socket, `drop` drops it unclosed. Every message is recorded as
/// a `ws` call.
async fn fake_terminal(
    mut socket: axum::extract::ws::WebSocket,
    id: String,
    uri: axum::http::Uri,
    calls: Calls,
) {
    use axum::extract::ws::Message;
    let record = |path: &str, value: Value| {
        calls
            .lock()
            .unwrap()
            .push(("ws".into(), path.into(), value));
    };
    record(&format!("/terminal/{id}"), json!(uri.query()));
    let text = |value: Value| Message::Text(value.to_string().into());
    if id == "term-gone" {
        let refusal = json!({ "type": "error", "message": "Terminal not found" });
        let _ = socket.send(text(refusal)).await;
        while socket.recv().await.is_some() {}
        return;
    }
    for message in [
        text(json!({ "type": "attached" })),
        text(json!({ "type": "ping" })),
        Message::Binary("hello\r\n".into()),
    ] {
        let _ = socket.send(message).await;
    }
    while let Some(Ok(message)) = socket.recv().await {
        let Message::Text(raw) = message else {
            continue;
        };
        let message: Value = serde_json::from_str(&raw).unwrap();
        record("message", message.clone());
        let reply = match (message["type"].as_str(), message["data"].as_str()) {
            (Some("input"), Some("q")) => text(json!({ "type": "exit", "exitCode": 3 })),
            (Some("input"), Some("close")) => Message::Close(None),
            (Some("input"), Some("drop")) => return,
            (Some("input"), Some(data)) => Message::Binary(format!("echo:{data}\r\n").into()),
            (Some("resize"), _) => {
                Message::Binary(format!("size:{}x{}\r\n", message["cols"], message["rows"]).into())
            }
            _ => continue,
        };
        let _ = socket.send(reply).await;
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub endpoint: String,
    pub unknown: Unknown,
    calls: Calls,
}

impl Rig {
    /// The golden's answers, with `extra` host answers on top and the `gone` ones left out; an
    /// `api:` path is the local API's.
    pub fn new(extra: Value, gone: &[&str]) -> Self {
        let mut answers: Value = serde_json::from_str(&golden("host.json")).unwrap();
        let table = |path: &str| match path.strip_prefix("api:") {
            Some(path) => ("localApi", path.to_owned()),
            None => ("host", path.to_owned()),
        };
        for (path, data) in extra.as_object().into_iter().flatten() {
            let (at, path) = table(path);
            answers[at][path] = data.clone();
        }
        for path in gone {
            let (at, path) = table(path);
            answers[at].as_object_mut().unwrap().remove(&path);
        }
        let (unknown, calls) = (Unknown::default(), Calls::default());
        let endpoint = serve(answers, unknown.clone(), calls.clone());
        let dir = tempfile::tempdir().unwrap();
        let host_dir = dir.path().join("home/.organon/host").join(ORG);
        std::fs::create_dir_all(&host_dir).unwrap();
        // The harness's pid is a `sleep` named organon-host; reads only check that it lives.
        let manifest = json!({
            "pid": std::process::id(), "endpoint": endpoint, "authToken": "host-token",
            "startedAt": 1_767_225_600_000_i64, "organizationId": ORG,
        });
        std::fs::write(host_dir.join("manifest.json"), manifest.to_string()).unwrap();
        // One installed plugin skill, for `skills list`.
        let plugins = dir.path().join("home/.organon/plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let ledger = json!({ "version": 1, "plugins": [{
            "name": "golden", "marketplace": "golden-market", "version": "1.0.0",
            "installedAt": "2026-01-01T00:00:00.000Z", "enabled": true,
        }] });
        std::fs::write(plugins.join("installed_plugins.json"), ledger.to_string()).unwrap();
        let skill = dir.path().join("home/.agents/skills/golden-review");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: review\ndescription: Review a diff before a PR\n---\n",
        )
        .unwrap();
        Self {
            dir,
            endpoint,
            unknown,
            calls,
        }
    }

    /// The host calls since the last take, sorted (parallel reads arrive in any order). The
    /// local API's calls are the login's, the same for every command, and left out.
    pub fn host_calls(&self) -> Vec<(String, Value)> {
        let mut calls: Vec<(String, Value)> = std::mem::take(&mut *self.calls.lock().unwrap())
            .into_iter()
            .filter(|(table, _, _)| table == "host")
            .map(|(_, path, input)| (path, input))
            .collect();
        calls.sort_by_key(|(path, input)| format!("{path} {input}"));
        calls
    }

    /// The terminal socket's connections and messages so far, in order; other calls stay.
    pub fn ws_calls(&self) -> Vec<(String, Value)> {
        let mut calls = self.calls.lock().unwrap();
        let (ws, rest): (Vec<Call>, Vec<Call>) = std::mem::take(&mut *calls)
            .into_iter()
            .partition(|(table, _, _)| table == "ws");
        *calls = rest;
        ws.into_iter()
            .map(|(_, path, input)| (path, input))
            .collect()
    }

    /// The local API's calls since the last take, in order.
    pub fn api_calls(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.calls.lock().unwrap())
            .into_iter()
            .filter(|(table, _, _)| table == "localApi")
            .map(|(_, path, input)| (path, input))
            .collect()
    }

    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// The binary with the rig's environment, not started.
    pub fn command(&self, argv: &[&str]) -> Command {
        let home = self.home();
        let mut command = Command::new(env!("CARGO_BIN_EXE_organon"));
        command
            .args(argv)
            .current_dir(&home)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("ORGANON_HOME_DIR", home.join(".organon"))
            .env("ORGANON_API_URL", &self.endpoint)
            .env("ORGANON_API_KEY", "sk_live_golden")
            .env("ORGANON_ORGANIZATION_ID", ORG)
            .env("HOST_CLIENT_ID", "host-golden")
            .env("TZ", "UTC")
            .env("LANG", "C")
            .env("NO_COLOR", "1");
        command
    }

    pub fn run(&self, argv: &[&str], extra: &[(&str, &str)]) -> (i32, String, String) {
        let home = self.home();
        let app_home = home.join(".organon");
        let out = self
            .command(argv)
            .envs(extra.iter().copied())
            .output()
            .unwrap();
        let normalise = |bytes: Vec<u8>| {
            String::from_utf8(bytes)
                .unwrap()
                .replace(&self.endpoint, "http://127.0.0.1:45678")
                .replace(&app_home.display().to_string(), "<organon-home>")
                .replace(&home.display().to_string(), "<home>")
                .replace(&self.dir.path().display().to_string(), "<tmp>")
        };
        (
            out.status.code().unwrap_or(-1),
            normalise(out.stdout),
            normalise(out.stderr),
        )
    }
}

/// superjson of a plain JSON value.
pub fn wire(value: Value) -> Value {
    json!({ "json": value })
}
