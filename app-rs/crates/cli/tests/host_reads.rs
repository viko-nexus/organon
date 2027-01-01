//! The host read commands of the built binary against the golden rig of step 30-2
//! (app/packages/cli/test/golden/harness.ts): the same canned answers (`host.json`, written from
//! `host.ts`), one stub serving the local API under `/api/trpc/` and the host under `/trpc/`, a
//! throwaway HOME with a host manifest, and the harness's environment and normalisation.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

const ORG: &str = "00000000-0000-4000-8000-000000000001";
const WORKSPACE: &str = "00000000-0000-4000-8000-000000000004";

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/cli/test/golden")
}

fn golden(name: &str) -> String {
    std::fs::read_to_string(golden_dir().join(name)).unwrap()
}

type Unknown = Arc<Mutex<BTreeSet<String>>>;

/// `serveFixtureHost`: batch answers from `answers`, `NOT_FOUND` (recorded) for the rest, worded
/// as the Rust host words it.
fn serve(answers: Value, unknown: Unknown) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let answer = move |uri: axum::http::Uri| {
                let (answers, unknown) = (answers.clone(), unknown.clone());
                async move {
                    let (table, rest) = match uri.path() {
                        p if p.starts_with("/api/trpc/") => ("localApi", &p[10..]),
                        p if p.starts_with("/trpc/") => ("host", &p[6..]),
                        _ => return (axum::http::StatusCode::NOT_FOUND, String::new()),
                    };
                    let paths = percent_decode(rest);
                    let results: Vec<Value> = paths
                        .split(',')
                        .map(|path| match answers[table].get(path) {
                            Some(data) => json!({ "result": { "data": data } }),
                            None => {
                                unknown.lock().unwrap().insert(format!("{table} {path}"));
                                json!({ "error": { "json": {
                                    "message": format!("No procedure found on path \"{path}\""),
                                    "code": -32004,
                                    "data": { "code": "NOT_FOUND", "httpStatus": 404, "path": path },
                                } } })
                            }
                        })
                        .collect();
                    let batch = uri.query().is_some_and(|q| q.split('&').any(|p| p.starts_with("batch=")));
                    let body = if batch { json!(results) } else { results[0].clone() };
                    (axum::http::StatusCode::OK, body.to_string())
                }
            };
            let app = axum::Router::new().fallback(answer);
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    url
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

struct Rig {
    dir: tempfile::TempDir,
    endpoint: String,
    unknown: Unknown,
}

impl Rig {
    /// The golden's answers, with `extra` host answers on top and the `gone` ones left out.
    fn new(extra: Value, gone: &[&str]) -> Self {
        let mut answers: Value = serde_json::from_str(&golden("host.json")).unwrap();
        for (path, data) in extra.as_object().into_iter().flatten() {
            answers["host"][path] = data.clone();
        }
        for path in gone {
            answers["host"].as_object_mut().unwrap().remove(*path);
        }
        let unknown = Unknown::default();
        let endpoint = serve(answers, unknown.clone());
        let dir = tempfile::tempdir().unwrap();
        let host_dir = dir.path().join("home/.organon/host").join(ORG);
        std::fs::create_dir_all(&host_dir).unwrap();
        // The harness's pid is a `sleep` named organon-host; reads only check that it lives.
        let manifest = json!({
            "pid": std::process::id(), "endpoint": endpoint, "authToken": "host-token",
            "startedAt": 1_767_225_600_000_i64, "organizationId": ORG,
        });
        std::fs::write(host_dir.join("manifest.json"), manifest.to_string()).unwrap();
        Self {
            dir,
            endpoint,
            unknown,
        }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn run(&self, argv: &[&str], extra: &[(&str, &str)]) -> (i32, String, String) {
        let home = self.home();
        let app_home = home.join(".organon");
        let out = Command::new(env!("CARGO_BIN_EXE_organon"))
            .args(argv)
            .current_dir(&home)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("ORGANON_HOME_DIR", &app_home)
            .env("ORGANON_API_URL", &self.endpoint)
            .env("ORGANON_API_KEY", "sk_live_golden")
            .env("ORGANON_ORGANIZATION_ID", ORG)
            .env("HOST_CLIENT_ID", "host-golden")
            .env("TZ", "UTC")
            .env("LANG", "C")
            .env("NO_COLOR", "1")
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

/// The golden cases of the ported host read commands.
const CASES: &[&str] = &[
    "projects.list",
    "workspaces.list",
    "workspaces.list.default-host",
    "workspaces.get",
    "terminals.list",
    "terminals.read",
    "agents.list",
    "sessions.list",
    "panes.list",
    "snapshot",
];

#[test]
fn read_commands_print_what_the_ts_cli_printed() {
    let rig = Rig::new(json!({}), &[]);
    let results: Value = serde_json::from_str(&golden("results.json")).unwrap();
    for name in CASES {
        for file in [
            format!("commands/{name}.json"),
            format!("commands/{name}.txt"),
        ] {
            let case = &results[&file];
            let argv: Vec<&str> = case["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let (code, stdout, stderr) = rig.run(&argv, &[]);
            assert_eq!(
                (code, stdout.as_str(), stderr.as_str()),
                (
                    case["exitCode"].as_i64().unwrap() as i32,
                    golden(&file).as_str(),
                    case["stderr"].as_str().unwrap()
                ),
                "{file}"
            );
        }
    }
    assert_eq!(*rig.unknown.lock().unwrap(), BTreeSet::new());
}

/// superjson of a plain JSON value.
fn wire(value: Value) -> Value {
    json!({ "json": value })
}

#[test]
fn reads_without_a_golden() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let rig = Rig::new(
        json!({
            "terminalAgents.listByWorkspace": wire(json!([{
                "terminalId": "term-1", "agentId": "claude", "lastEventType": "PermissionRequest",
                "lastEventAt": now - 5_000, "startedAt": now - 600_000,
            }])),
            "terminal.hasRunningProcess": wire(json!({ "running": true })),
            "terminalAgents.transcript": wire(json!({ "text": "hello from claude" })),
            "sessions.read": wire(json!({ "ok": true, "envelopes": [
                { "event": { "type": "item", "item": { "kind": "agent_message", "text": "done" } } },
            ] })),
            "notifications.show": wire(json!({ "shown": true })),
        }),
        &[],
    );
    let ws = ["--workspace", WORKSPACE];

    let (code, out, err) = rig.run(
        &["agents", "explain", ws[0], ws[1], "--terminal", "term-1"],
        &[],
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        "claude is blocked.\nWhy: its recorded event is PermissionRequest, which means it asked for permission to run a tool and is waiting on you.\nThe last hook arrived 5 seconds ago; the session started 10 minutes ago.\n"
    );
    let (_, out, _) = rig.run(
        &[
            "agents",
            "explain",
            ws[0],
            ws[1],
            "--terminal",
            "term-9",
            "--json",
        ],
        &[],
    );
    let explained: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(explained["state"], "none");
    assert_eq!(explained["terminalId"], "term-9");
    assert_eq!(explained["lastEventType"], Value::Null);

    let (_, out, _) = rig.run(
        &["agents", "read", ws[0], ws[1], "--terminal", "term-1"],
        &[],
    );
    assert_eq!(out, "hello from claude\n");
    let (_, out, _) = rig.run(&["sessions", "read", ws[0], ws[1], "--session", "s1"], &[]);
    assert_eq!(out, "[agent] done\n");

    // Inside an Organon terminal, a click opens that terminal.
    let (code, out, _) = rig.run(
        &["notifications", "show", "Built", "--json"],
        &[
            ("ORGANON_WORKSPACE_ID", WORKSPACE),
            ("ORGANON_TERMINAL_ID", "term-1"),
        ],
    );
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({ "shown": true, "target": { "workspaceId": WORKSPACE, "terminalId": "term-1" } })
    );

    let (_, out, _) = rig.run(&["ws", "get", WORKSPACE, "-f", "branch"], &[]);
    assert_eq!(out, "fix-tests\n");
    // An empty value prints the JSON, as `if (message)` falls through.
    let (_, out, _) = rig.run(&["ws", "get", WORKSPACE, "-f", "taskId"], &[]);
    assert!(out.starts_with("{\n  \"id\""), "{out}");
    assert_eq!(
        rig.run(&["workspaces", "get", WORKSPACE, "-f", "nope"], &[])
            .2,
        "Error: Unknown field: nope\nHint: Available fields: id, name, branch, type, projectId, projectName, hostId, hostName, taskId, worktreePath, worktreeExists, createdAt, url, webUrl\n"
    );
    assert_eq!(
        rig.run(&["workspaces", "get"], &[]).2,
        "Error: No workspace id\nHint: Pass an id or run inside a workspace where $ORGANON_WORKSPACE_ID is set\n"
    );
    assert_eq!(
        rig.run(
            &[
                "ws",
                "list",
                "--tag",
                "GOLDEN",
                "-s",
                "FIX",
                "--project",
                "golden"
            ],
            &[]
        )
        .1,
        golden("commands/workspaces.list.txt")
    );
    assert_eq!(
        rig.run(&["ws", "list", "--tag", "other"], &[]).1,
        "No results.\n"
    );
    assert_eq!(
        rig.run(&["ws", "list", "--tag", " "], &[]).2,
        "Error: Invalid --tag value\nHint: Tags are 1-64 characters after trimming\n"
    );

    assert_eq!(
        rig.run(&["terminals", "list", ws[0], "nope", "--local"], &[])
            .2,
        "Error: Workspace not found on host host-golden: nope\nHint: Pass --host <id> if it lives on another machine\n"
    );
    assert_eq!(
        rig.run(&["snapshot", "--workspace", "nope"], &[]).2,
        "Error: Workspace nope is not on this host\nHint: List them with `organon workspaces list`, or pass --host\n"
    );
    assert_eq!(
        rig.run(&["agents", "list"], &[]).2,
        "Error: Target host required\nHint: Pass --local for this machine, or --host <id> for a specific host.\n"
    );
    assert_eq!(
        rig.run(&["projects", "list", "--local", "--host", "x"], &[])
            .2,
        "Error: Pass either --host or --local, not both\nHint: Use --local for this machine, --host <id> for a specific host.\n"
    );
    assert_eq!(
        rig.run(
            &["term", "list", ws[0], ws[1]],
            &[("ORGANON_ORGANIZATION_ID", "")]
        )
        .2,
        "Error: No active organization\nHint: Run: organon organization switch <id-or-slug>\n"
    );
    // `term-9` has no live row, so explain asked for the saved one.
    assert_eq!(
        *rig.unknown.lock().unwrap(),
        BTreeSet::from(["host terminalAgents.get".to_owned()])
    );
}

#[test]
fn an_old_host_is_told_to_update() {
    let rig = Rig::new(
        json!({}),
        &["panes.list", "sessions.list", "notifications.show"],
    );
    assert_eq!(
        rig.run(&["panes", "list", "--workspace", WORKSPACE], &[]).2,
        "Error: This host is too old for `organon panes`\nHint: Update the Organon desktop app on that host\n"
    );
    assert_eq!(
        rig.run(
            &["sessions", "list", "--local", "--workspace", WORKSPACE],
            &[]
        )
        .2,
        "Error: This host is too old for `organon sessions` — update host-service\nHint: Update host-service or the Organon desktop app on that host\n"
    );
    assert_eq!(
        rig.run(&["notifications", "show", "x"], &[]).2,
        "Error: This host is too old for `organon notifications show`\nHint: Update the Organon desktop app on that host\n"
    );
    // A snapshot of a host without `panes` shows no layout.
    let (code, out, _) = rig.run(&["snapshot"], &[]);
    assert_eq!(
        (code, out.as_str()),
        (
            0,
            "golden / fix-tests  [fix-tests]  00000000-0000-4000-8000-000000000004\n  terminal term-1  \"claude\"  claude · idle\n"
        )
    );
}
