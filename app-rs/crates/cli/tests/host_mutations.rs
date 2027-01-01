//! The host mutation commands of the built binary against the golden rig (tests/common): for each
//! command, the tRPC procedures and inputs the TS command sends (from its source), and what it
//! prints with and without `--json`. The mutations have no output golden of the TS CLI.

#![recursion_limit = "512"]

mod common;

use base64::Engine;
use common::{Rig, WORKSPACE, wire};
use serde_json::{Value, json};

const PROJECT: &str = "00000000-0000-4000-8000-000000000003";
const NEW_WS: &str = "00000000-0000-4000-8000-000000000007";
const EXT: &str = "abcdefghijklmnopabcdefghijklmnop";
const U: &str = "<undefined>";

fn layout() -> Value {
    let golden: Value = serde_json::from_str(&common::golden("host.json")).unwrap();
    let mut layout = golden["host"]["panes.list"]["json"]["layout"].clone();
    layout["sidebar"] =
        json!({ "open": true, "fullScreen": false, "activeTabId": null, "tabs": [] });
    layout
}

/// The canned answers of every mutation, in the wire form.
fn answers(event: &str) -> Value {
    let placed = json!({ "paneId": "pane-3", "tabId": "tab-2", "layout": layout() });
    let created = json!({ "workspace": { "id": NEW_WS, "name": "wt" }, "alreadyExists": false });
    let mut answers = json!({
        "terminal.createSession": { "terminalId": "term-2" },
        "terminal.killSession": { "success": true },
        "terminal.send": { "terminalId": "term-1", "submitted": true },
        "terminal.writeInput": { "success": true },
        "terminal.transcript": { "text": "$ make\nok\n" },
        "terminalAgents.listByWorkspace": [{
            "terminalId": "term-1", "agentId": "claude", "lastEventType": event, "lastEventAt": 1000,
        }],
        "terminalAgents.clearWorkspaceStatuses": { "success": true },
        "agents.run": { "sessionId": "term-3", "label": "Claude" },
        "attachments.upload": { "attachmentId": "att-1" },
        "panes.close": { "terminalId": "term-2", "layout": layout() },
        "panes.equalize": placed, "panes.focus": placed, "panes.move": placed,
        "panes.moveToNewTab": placed, "panes.newTab": placed, "panes.open": placed,
        "panes.resize": placed, "panes.sidebar": placed, "panes.split": placed,
        "panes.swap": placed,
        "browser.open": { "paneId": "pane-2", "url": "http://localhost:3000/" },
        "browser.navigate": { "success": true },
        "browser.eval": { "result": { "a": 1 } },
        "browser.console": { "entries": [
            { "level": "log", "message": "one" },
            { "level": "warn", "message": "two" },
            { "level": "error", "message": "three" },
        ] },
        "browser.screenshot": { "base64": "iVBORw0KGgo=" },
        "browser.extensions.list": { "extensions": [
            { "id": EXT, "name": "uBlock", "version": "1.0", "pinned": true },
        ] },
        "browser.extensions.install": {
            "status": "installed", "extension": { "id": EXT, "name": "uBlock", "version": "1.0" },
        },
        "browser.extensions.setPinned": { "success": true },
        "browser.extensions.remove": { "success": true },
        "browser.importSources": { "sources": [
            { "id": "src-1", "browserName": "Google Chrome", "profileName": "Default" },
            { "id": "src-2", "browserName": "Opera", "profileName": "Work" },
        ] },
        "browser.importCookies": { "imported": 3, "skipped": 1, "keyUnavailable": false },
        "skillLibrary.get": {
            "slug": "review-diff", "revision": 2, "path": "/work/.skills/review-diff/2",
            "description": "Use when reviewing a diff", "instructions": "Read the diff.",
        },
        "skillLibrary.saveFolder": {
            "slug": "review-diff", "revision": 3, "path": "/work/.skills/review-diff/3",
        },
        "agentProfiles.listSkills": { "skills": [
            { "slug": "review-diff", "revision": 2, "enabled": true },
        ] },
        "agentProfiles.installSkill": { "success": true },
        "workspaces.create": created, "workspaces.createLocal": created,
        "workspaces.createSession": created,
        "workspace.update": { "id": WORKSPACE, "name": "renamed" },
        "workspace.delete": { "found": true, "warnings": [] },
        "project.create": { "id": "proj-2" },
        "project.setup": { "projectId": PROJECT },
        "sessions.create": { "sessionId": "session-2", "label": "Claude" },
        "sessions.close": { "success": true },
        "sessions.get": { "session": { "sessionId": "session-1" } },
        "sessions.resume": { "sessionId": "session-1", "label": "Claude" },
        "sessions.send": { "itemId": "item-1", "queued": false },
    });
    for (_, value) in answers.as_object_mut().unwrap() {
        *value = wire(value.take());
    }
    answers
}

fn calls(rows: Value) -> Vec<(String, Value)> {
    let mut calls: Vec<(String, Value)> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c[0].as_str().unwrap().to_owned(), c[1].clone()))
        .collect();
    calls.sort_by_key(|(path, input)| format!("{path} {input}"));
    calls
}

/// Runs `argv` with `--json`, then without: the calls of the first, its JSON and the text.
fn both(rig: &Rig, argv: &[&str]) -> (Vec<(String, Value)>, Value, String) {
    let mut json_argv = argv.to_vec();
    json_argv.push("--json");
    let (code, out, err) = rig.run(&json_argv, &[]);
    assert_eq!((code, err.as_str()), (0, ""), "{argv:?}");
    let calls = rig.host_calls();
    let data: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{argv:?}: {out}"));
    let (code, text, err) = rig.run(argv, &[]);
    assert_eq!((code, err.as_str()), (0, ""), "{argv:?}");
    rig.host_calls();
    (calls, data, text)
}

fn error(rig: &Rig, argv: &[&str]) -> String {
    let (code, out, err) = rig.run(argv, &[]);
    assert_eq!((code, out.as_str()), (1, ""), "{argv:?}");
    rig.host_calls();
    err
}

const WS: [&str; 2] = ["--workspace", WORKSPACE];

fn ws_list() -> Value {
    json!(["workspace.list", U])
}

#[test]
fn terminals_and_agents() {
    let rig = Rig::new(answers("Stop"), &[]);
    let (calls_, data, text) = both(
        &rig,
        &["terminals", "create", WS[0], WS[1], "--command", "make"],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminal.createSession", { "workspaceId": WORKSPACE, "initialCommand": "make" }],
        ]))
    );
    assert_eq!(data, json!({ "terminalId": "term-2" }));
    assert_eq!(
        text,
        format!("Created terminal term-2 in workspace {WORKSPACE}\n")
    );

    let (calls_, data, text) = both(
        &rig,
        &["terminals", "close", WS[0], WS[1], "--terminal", "term-2"],
    );
    assert_eq!(
        calls_,
        calls(
            json!([ws_list(), ["terminal.killSession", { "terminalId": "term-2", "workspaceId": WORKSPACE }]])
        )
    );
    assert_eq!(data, json!({ "success": true }));
    assert_eq!(text, "Closed terminal term-2\n");

    let (calls_, data, text) = both(
        &rig,
        &[
            "terminals",
            "send",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--text",
            "hi",
            "--no-submit",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminal.send", { "workspaceId": WORKSPACE, "terminalId": "term-1", "text": "hi", "submit": false }],
        ]))
    );
    assert_eq!(data, json!({ "terminalId": "term-1", "submitted": true }));
    assert_eq!(text, "Sent to terminal term-1\n");

    // An interrupt is not waited on for a newer hook event; an idle agent needs no clearing.
    let (calls_, data, text) = both(
        &rig,
        &[
            "terminals",
            "send",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--keys",
            "esc, ctrl+c",
            "--wait",
            "--until",
            "idle",
        ],
    );
    let by_ws = json!({ "workspaceId": WORKSPACE });
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminalAgents.listByWorkspace", by_ws],
            ["terminal.writeInput", { "workspaceId": WORKSPACE, "terminalId": "term-1", "data": "\u{1b}" }],
            ["terminal.writeInput", { "workspaceId": WORKSPACE, "terminalId": "term-1", "data": "\u{3}" }],
            ["terminalAgents.listByWorkspace", by_ws],
            ["terminalAgents.listByWorkspace", by_ws],
        ]))
    );
    assert_eq!(
        data,
        json!({ "terminalId": "term-1", "keys": 2, "state": "idle" })
    );
    assert_eq!(text, "Sent to terminal term-1; agent is idle\n");

    let (calls_, data, text) = both(
        &rig,
        &[
            "terminals",
            "wait",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--match",
            r"\d+ pass",
            "--max-lines",
            "5",
        ],
    );
    let snapshot = json!({ "terminalId": "term-1", "workspaceId": WORKSPACE, "maxLines": 5 });
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminal.snapshot", snapshot],
            ["terminal.list", by_ws]
        ]))
    );
    assert_eq!(data, json!({ "terminalId": "term-1", "matched": "3 pass" }));
    assert_eq!(text, "3 pass\n");
    // A terminal that is gone gets one more read of its screen, then the exit is reported.
    assert_eq!(
        error(
            &rig,
            &[
                "terminals",
                "wait",
                WS[0],
                WS[1],
                "--terminal",
                "term-9",
                "--match",
                "nope"
            ]
        ),
        "Error: Terminal term-9 exited without a match for nope\nHint: Read its last screen with `organon terminals read`\n"
    );
    assert!(
        error(
            &rig,
            &[
                "terminals",
                "wait",
                WS[0],
                WS[1],
                "--terminal",
                "term-1",
                "--match",
                "("
            ]
        )
        .starts_with("Error: --match is not a valid regular expression\nHint: regex parse error")
    );

    let (calls_, data, text) = both(
        &rig,
        &["agents", "wait", WS[0], WS[1], "--terminal", "term-1"],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminalAgents.listByWorkspace", by_ws]
        ]))
    );
    assert_eq!(
        data,
        json!({ "terminalId": "term-1", "state": "idle", "lastEventType": "Stop" })
    );
    assert_eq!(text, "Agent in terminal term-1 is idle\n");

    let attachment = rig.home().join("notes.md");
    std::fs::write(&attachment, "hello").unwrap();
    let (calls_, data, text) = both(
        &rig,
        &[
            "agents",
            "create",
            WS[0],
            WS[1],
            "--agent",
            "claude",
            "--prompt",
            "hi",
            "--model",
            "opus",
            "--attachment-id",
            "pre-1",
            "--attachment",
            "notes.md",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["attachments.upload", {
                "data": { "kind": "base64", "data": base64::engine::general_purpose::STANDARD.encode("hello") },
                "mediaType": "text/markdown", "originalFilename": "notes.md",
            }],
            ["agents.run", {
                "workspaceId": WORKSPACE, "agent": "claude", "prompt": "hi", "model": "opus",
                "attachmentIds": ["pre-1", "att-1"],
            }],
        ]))
    );
    assert_eq!(data, json!({ "sessionId": "term-3", "label": "Claude" }));
    assert_eq!(
        text,
        format!("Launched Claude (terminal term-3) in workspace {WORKSPACE}\n")
    );

    // A handoff names the agent of the source terminal and carries its transcript.
    let (calls_, _, text) = both(
        &rig,
        &[
            "agents",
            "create",
            WS[0],
            WS[1],
            "--agent",
            "codex",
            "--from-terminal",
            "term-1",
            "--context-chars",
            "100",
        ],
    );
    let prompt = calls_
        .iter()
        .find(|(path, _)| path == "agents.run")
        .map(|(_, input)| input["prompt"].as_str().unwrap().to_owned())
        .unwrap();
    assert!(prompt.starts_with("Continue the work from a previous Claude terminal session.\n"));
    assert!(
        prompt.ends_with("Source terminal: term-1\n\n```terminal-session-context\n$ make\nok\n```")
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminal.transcript", { "workspaceId": WORKSPACE, "terminalId": "term-1", "maxChars": 100 }],
            ["terminalAgents.listByWorkspace", by_ws],
            ["settings.agentConfigs.list", U],
            ["agents.run", { "workspaceId": WORKSPACE, "agent": "codex", "prompt": prompt }],
        ]))
    );
    assert_eq!(
        text,
        format!(
            "Handed term-1 off to Claude with {} characters of context (terminal term-3)\n",
            prompt.encode_utf16().count()
        )
    );
    assert_eq!(
        error(
            &rig,
            &[
                "agents",
                "create",
                WS[0],
                WS[1],
                "--agent",
                "c",
                "--resume-session",
                "a",
                "--fork-session",
                "b"
            ]
        ),
        "Error: Choose one session operation\nHint: Pass one of --resume-session, --fork-session, not several\n"
    );
    assert_eq!(
        error(&rig, &["agents", "create", WS[0], WS[1], "--agent", "c"]),
        "Error: Missing --prompt\nHint: Pass --prompt, --resume-session, --fork-session, or --from-terminal\n"
    );
    assert_eq!(
        error(
            &rig,
            &["terminals", "send", WS[0], WS[1], "--terminal", "t"]
        ),
        "Error: Pass exactly one of --text or --keys\n"
    );
    assert_eq!(*rig.unknown.lock().unwrap(), Default::default());
}

#[test]
fn an_interrupted_turn_is_cleared() {
    let rig = Rig::new(answers("Start"), &[]);
    let (calls_, data, _) = both(
        &rig,
        &[
            "terminals",
            "send",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--keys",
            "esc",
            "--wait",
            "--until",
            "working",
        ],
    );
    let by_ws = json!({ "workspaceId": WORKSPACE });
    let terminal = json!({ "workspaceId": WORKSPACE, "terminalId": "term-1" });
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["terminalAgents.listByWorkspace", by_ws],
            ["terminal.writeInput", { "workspaceId": WORKSPACE, "terminalId": "term-1", "data": "\u{1b}" }],
            ["terminalAgents.listByWorkspace", by_ws],
            ["terminalAgents.clearWorkspaceStatuses", terminal],
            ["terminalAgents.listByWorkspace", by_ws],
        ]))
    );
    assert_eq!(
        data,
        json!({ "terminalId": "term-1", "keys": 1, "state": "working" })
    );
}

#[test]
fn panes() {
    let rig = Rig::new(answers("Stop"), &[]);
    let pane = |op: &str, fields: Value| {
        let mut input = json!({ "workspaceId": WORKSPACE });
        input
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        json!([format!("panes.{op}"), input])
    };
    let cases: Vec<(Vec<&str>, Value, &str)> = vec![
        (
            vec!["close", "--pane", "pane-1"],
            json!([pane(
                "close",
                json!({ "paneId": "pane-1", "keepTerminal": false })
            )]),
            "Closed pane-1; ended terminal term-2\n",
        ),
        (
            vec!["close", "--pane", "pane-1", "--keep-terminal"],
            json!([pane(
                "close",
                json!({ "paneId": "pane-1", "keepTerminal": true })
            )]),
            "Closed pane-1\n",
        ),
        (
            vec!["equalize", "--tab", "tab-1"],
            json!([pane("equalize", json!({ "tabId": "tab-1" }))]),
            "Equalized tab tab-1\n",
        ),
        (
            vec!["equalize"],
            json!([pane("equalize", json!({}))]),
            "Equalized every tab\n",
        ),
        (
            vec!["focus", "--pane", "pane-2"],
            json!([pane("focus", json!({ "paneId": "pane-2" }))]),
            "Focused pane-2\n",
        ),
        (
            vec![
                "move",
                "--pane",
                "pane-2",
                "--to",
                "pane-1",
                "--direction",
                "down",
            ],
            json!([pane(
                "move",
                json!({ "paneId": "pane-2", "targetPaneId": "pane-1", "direction": "down" })
            )]),
            "",
        ),
        (
            vec!["move", "--pane", "pane-2", "--sidebar"],
            json!([pane(
                "moveToNewTab",
                json!({ "paneId": "pane-2", "area": "sidebar" })
            )]),
            "",
        ),
        (
            vec!["move", "--pane", "pane-2", "--new-tab"],
            json!([pane("moveToNewTab", json!({ "paneId": "pane-2" }))]),
            "",
        ),
        (
            vec!["new-tab", "--command", "make", "--focus", "--sidebar"],
            json!([
                ["terminal.createSession", { "workspaceId": WORKSPACE, "initialCommand": "make" }],
                pane("newTab", json!({ "terminalId": "term-2", "area": "sidebar", "focus": true })),
            ]),
            "New tab tab-2: pane pane-3, terminal term-2\n",
        ),
        (
            vec!["new-tab", "--session", "session-1"],
            json!([pane("newTab", json!({ "sessionId": "session-1" }))]),
            "New tab tab-2: pane pane-3, chat session session-1\n",
        ),
        (
            vec!["open", "file", "src/app.ts", "--line", "40", "--background"],
            json!([pane(
                "open",
                json!({ "tool": "file", "path": "src/app.ts", "line": 40, "background": true })
            )]),
            "Sidebar file src/app.ts: pane pane-3 in tab tab-2\n",
        ),
        (
            vec!["open", "browser", "--url", "http://localhost:3000"],
            json!([pane(
                "open",
                json!({ "tool": "browser", "url": "http://localhost:3000" })
            )]),
            "Sidebar browser: pane pane-3 in tab tab-2\n",
        ),
        (
            vec!["resize", "--pane", "pane-1", "--ratio", "0.345"],
            json!([pane(
                "resize",
                json!({ "paneId": "pane-1", "ratio": 0.345 })
            )]),
            "Resized pane-1 to 35%\n",
        ),
        (
            vec!["sidebar", "show", "--full-screen"],
            json!([pane("sidebar", json!({ "open": true, "fullScreen": true }))]),
            "Sidebar shown full screen\n",
        ),
        (
            vec!["sidebar", "hide"],
            json!([pane("sidebar", json!({ "open": false }))]),
            "Sidebar hidden\n",
        ),
        (
            vec![
                "split",
                "--pane",
                "pane-1",
                "--direction",
                "right",
                "--terminal",
                "term-1",
            ],
            json!([pane(
                "split",
                json!({ "paneId": "pane-1", "direction": "right", "terminalId": "term-1" })
            )]),
            "Split pane-1 right: pane pane-3, terminal term-1\n",
        ),
        (
            vec!["swap", "--pane", "pane-1", "--with", "pane-2"],
            json!([pane(
                "swap",
                json!({ "paneId": "pane-1", "withPaneId": "pane-2" })
            )]),
            "Swapped pane-1 and pane-2\n",
        ),
    ];
    for (args, expected, summary) in cases {
        let mut argv = vec!["panes"];
        argv.extend(&args);
        argv.extend(WS);
        let (calls_, data, text) = both(&rig, &argv);
        assert_eq!(calls_, calls(expected), "{args:?}");
        assert!(data["layout"].is_object(), "{args:?}");
        assert!(text.starts_with(summary), "{args:?}: {text}");
    }
    assert_eq!(
        error(
            &rig,
            &[
                "panes",
                "split",
                WS[0],
                WS[1],
                "--pane",
                "p",
                "--direction",
                "up",
                "--terminal",
                "t",
                "--command",
                "x"
            ]
        ),
        "Error: --command only applies to a new terminal\nHint: Drop --terminal to create one, or drop --command\n"
    );
    assert_eq!(*rig.unknown.lock().unwrap(), Default::default());
}

#[test]
fn browser() {
    let rig = Rig::new(answers("Stop"), &[]);
    let pane = json!({ "workspaceId": WORKSPACE, "paneId": "pane-2" });
    let with = |extra: Value| {
        let mut input = pane.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        input
    };
    let p = ["--pane", "pane-2"];

    let (calls_, data, text) = both(
        &rig,
        &[
            "browser",
            "open",
            WS[0],
            WS[1],
            "--url",
            "http://localhost:3000",
            "--target",
            "new-tab",
            "--show",
        ],
    );
    assert_eq!(
        calls_,
        calls(
            json!([["browser.open", { "workspaceId": WORKSPACE, "url": "http://localhost:3000", "target": "new-tab", "show": true }]])
        )
    );
    assert_eq!(data["paneId"], "pane-2");
    assert_eq!(text, "Opened http://localhost:3000/\npane: pane-2\n");
    assert_eq!(
        error(
            &rig,
            &[
                "browser", "open", WS[0], WS[1], "--url", "x", "--target", "tab"
            ]
        ),
        "Error: Invalid --target: tab\nHint: Use `current-tab` or `new-tab`\n"
    );

    let (calls_, data, text) = both(
        &rig,
        &[
            "browser",
            "navigate",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--url",
            "http://x.test",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([[
            "browser.navigate",
            with(json!({ "url": "http://x.test" }))
        ]]))
    );
    assert_eq!(data, json!({ "ok": true }));
    assert_eq!(text, "Navigated pane-2\n");

    let (calls_, data, text) = both(
        &rig,
        &[
            "browser", "eval", WS[0], WS[1], p[0], p[1], "--code", "({a: 1})",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([[
            "browser.eval",
            with(json!({ "code": "({a: 1})" }))
        ]]))
    );
    assert_eq!(data, json!({ "result": { "a": 1 } }));
    assert_eq!(text, "{\n  \"a\": 1\n}\n");

    // `slice(length - maxLines)`: more lines than there are counts from the end again.
    let (calls_, data, text) = both(
        &rig,
        &[
            "browser",
            "console",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--max-lines",
            "2",
        ],
    );
    assert_eq!(calls_, calls(json!([["browser.console", pane]])));
    assert_eq!(data.as_array().unwrap().len(), 2);
    assert_eq!(text, "[warn] two\n[error] three\n");
    let (_, data, _) = both(
        &rig,
        &[
            "browser",
            "console",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--max-lines",
            "5",
        ],
    );
    assert_eq!(
        data,
        json!([{ "level": "warn", "message": "two" }, { "level": "error", "message": "three" }])
    );
    let (_, _, text) = both(
        &rig,
        &[
            "browser",
            "console",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--max-lines",
            "0",
        ],
    );
    assert_eq!(text, "No console output captured.\n");
    assert_eq!(
        error(
            &rig,
            &[
                "browser",
                "console",
                WS[0],
                WS[1],
                p[0],
                p[1],
                "--max-lines",
                "-1"
            ]
        ),
        "Error: --max-lines must be >= 0\n"
    );

    let (calls_, data, text) = both(&rig, &["browser", "screenshot", WS[0], WS[1], p[0], p[1]]);
    assert_eq!(calls_, calls(json!([["browser.screenshot", pane]])));
    assert_eq!(data, json!({ "base64": "iVBORw0KGgo=" }));
    assert_eq!(text, "iVBORw0KGgo=\n");
    let (_, data, text) = both(
        &rig,
        &[
            "browser",
            "screenshot",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--out",
            "shot.png",
        ],
    );
    assert_eq!(data, json!({ "path": "shot.png" }));
    assert_eq!(text, "Wrote shot.png\n");
    assert_eq!(
        std::fs::read(rig.home().join("shot.png")).unwrap(),
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
    );

    let (calls_, data, text) = both(&rig, &["browser", "extensions", "list"]);
    assert_eq!(calls_, calls(json!([["browser.extensions.list", U]])));
    assert_eq!(data[0]["id"], EXT);
    assert_eq!(text, format!("{EXT}\tuBlock 1.0\t(pinned)\n"));
    let url = format!("https://chromewebstore.google.com/detail/ublock/{EXT}?hl=en");
    let (calls_, _, text) = both(&rig, &["browser", "extensions", "install", &url]);
    assert_eq!(
        calls_,
        calls(json!([["browser.extensions.install", { "extensionId": EXT }]]))
    );
    assert_eq!(
        text,
        "Installed uBlock 1.0. Pin it to the toolbar from the Extensions menu.\n"
    );
    let (calls_, data, text) = both(&rig, &["browser", "extensions", "pin", EXT]);
    assert_eq!(
        calls_,
        calls(json!([["browser.extensions.setPinned", { "extensionId": EXT, "pinned": true }]]))
    );
    assert_eq!(data, json!({ "extensionId": EXT, "pinned": true }));
    assert_eq!(text, format!("Pinned {EXT}.\n"));
    let (calls_, _, text) = both(&rig, &["browser", "extensions", "unpin", EXT]);
    assert_eq!(
        calls_,
        calls(json!([["browser.extensions.setPinned", { "extensionId": EXT, "pinned": false }]]))
    );
    assert_eq!(text, format!("Unpinned {EXT}.\n"));
    let (calls_, data, text) = both(&rig, &["browser", "extensions", "remove", EXT]);
    assert_eq!(
        calls_,
        calls(json!([["browser.extensions.remove", { "extensionId": EXT }]]))
    );
    assert_eq!(data, json!({ "extensionId": EXT }));
    assert_eq!(text, format!("Removed {EXT}.\n"));
    assert_eq!(
        error(&rig, &["browser", "extensions", "pin", "nope"]),
        "Error: Not a Chrome extension ID or Web Store URL: nope\nHint: An ID is 32 letters from a to p, as in https://chromewebstore.google.com/detail/<name>/<id>\n"
    );

    let (calls_, _, text) = both(&rig, &["browser", "import-login", WS[0], WS[1], p[0], p[1]]);
    assert_eq!(calls_, calls(json!([["browser.importSources", U]])));
    assert_eq!(
        text,
        "Available browsers to import from (pass one with --from):\n  Google Chrome — Default\n  Opera — Work\n"
    );
    let (calls_, data, text) = both(
        &rig,
        &[
            "browser",
            "import-login",
            WS[0],
            WS[1],
            p[0],
            p[1],
            "--from",
            "chrome",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ["browser.importSources", U],
            [
                "browser.importCookies",
                with(json!({ "sourceId": "src-1" }))
            ]
        ]))
    );
    assert_eq!(data["imported"], 3);
    assert_eq!(
        text,
        "Imported 3 logins from Google Chrome — Default into pane-2 (1 skipped). Reload the pane to use them.\n"
    );
    assert_eq!(
        error(
            &rig,
            &[
                "browser",
                "import-login",
                WS[0],
                WS[1],
                p[0],
                p[1],
                "--from",
                "safari"
            ]
        ),
        "Error: No browser matching \"safari\"\nHint: Available: Google Chrome — Default, Opera — Work\n"
    );
    assert_eq!(*rig.unknown.lock().unwrap(), Default::default());
}

#[test]
fn skills_library() {
    let rig = Rig::new(answers("Stop"), &[]);
    let agent = [("ORGANON_AGENT_PROFILE_ID", "agent-1")];
    let run = |argv: &[&str]| {
        let (code, out, err) = rig.run(argv, &agent);
        assert_eq!((code, err.as_str()), (0, ""), "{argv:?}");
        (rig.host_calls(), out)
    };
    let (calls_, out) = run(&[
        "skills",
        "library",
        "read",
        "--name",
        "review-diff",
        "--revision",
        "2",
    ]);
    assert_eq!(
        calls_,
        calls(json!([["skillLibrary.get", { "slug": "review-diff", "revision": 2 }]]))
    );
    assert_eq!(
        out,
        "review-diff, revision 2: Use when reviewing a diff\n/work/.skills/review-diff/2\n\nRead the diff.\n"
    );

    let (calls_, out) = run(&[
        "skills",
        "library",
        "add",
        "--name",
        "review-diff",
        "--json",
    ]);
    assert_eq!(
        calls_,
        calls(json!([
            ["skillLibrary.get", { "slug": "review-diff" }],
            ["agentProfiles.listSkills", { "id": "agent-1" }],
            ["agentProfiles.installSkill", { "id": "agent-1", "path": "/work/.skills/review-diff/2" }],
        ]))
    );
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({ "slug": "review-diff", "revision": 2, "agent": "agent-1", "enabled": true })
    );

    // The folder goes as an absolute path, resolved from the working directory.
    std::fs::create_dir_all(rig.home().join("skill")).unwrap();
    let (calls_, out) = run(&[
        "skills",
        "library",
        "save",
        "--path",
        "./skill/../skill",
        "--revise",
        "2",
    ]);
    // `process.cwd()` is the real path (`/private/var`, not `/var`).
    let folder = std::fs::canonicalize(rig.home())
        .unwrap()
        .join("skill")
        .display()
        .to_string();
    assert_eq!(
        calls_,
        calls(json!([
            ["skillLibrary.saveFolder", { "path": folder, "expectedRevision": 2 }],
            ["agentProfiles.listSkills", { "id": "agent-1" }],
            ["agentProfiles.installSkill", { "id": "agent-1", "path": "/work/.skills/review-diff/3" }],
        ]))
    );
    assert_eq!(
        out,
        "Saved review-diff as revision 3 and gave it to agent agent-1. New chats use it.\n"
    );
    let (code, out, _) = rig.run(
        &["skills", "library", "save", "--path", "skill", "--json"],
        &[],
    );
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({ "slug": "review-diff", "revision": 3, "path": "/work/.skills/review-diff/3", "installed": false, "enabled": false })
    );
    assert_eq!(
        rig.host_calls(),
        calls(json!([["skillLibrary.saveFolder", { "path": folder, "expectedRevision": 0 }]]))
    );
    assert_eq!(
        error(&rig, &["skills", "library", "add", "--name", "x"]),
        "Error: No agent\nHint: This chat runs without one: pass --agent\n"
    );
}

#[test]
fn projects_worktrees_and_workspaces() {
    let rig = Rig::new(answers("Stop"), &[]);
    let (calls_, data, text) = both(
        &rig,
        &[
            "projects",
            "create",
            "--local",
            "--name",
            "demo",
            "--clone",
            "https://x.test/r.git",
            "--parent-dir",
            "/work",
        ],
    );
    assert_eq!(
        calls_,
        calls(
            json!([["project.create", { "name": "demo", "mode": { "kind": "clone", "parentDir": "/work", "url": "https://x.test/r.git" } }]])
        )
    );
    assert_eq!(data, json!({ "id": "proj-2" }));
    assert_eq!(text, "Created project \"demo\" on host host-golden\n");
    assert_eq!(
        error(
            &rig,
            &[
                "projects",
                "create",
                "--local",
                "--name",
                "demo",
                "--import",
                "/r",
                "--parent-dir",
                "/w"
            ]
        ),
        "Error: --parent-dir cannot be used with --import\nHint: --import takes the full repo path\n"
    );
    // The host knows the project already, so no origin goes with it.
    let (calls_, _, text) = both(
        &rig,
        &[
            "projects",
            "setup",
            PROJECT,
            "--local",
            "--path",
            "/work/golden",
            "--allow-relocate",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ["project.list", U],
            ["project.setup", { "projectId": PROJECT, "mode": { "kind": "import", "repoPath": "/work/golden", "allowRelocate": true } }],
        ]))
    );
    assert_eq!(
        text,
        format!("Set up project {PROJECT} on host host-golden\n")
    );
    let (calls_, _, _) = both(
        &rig,
        &[
            "projects",
            "setup",
            "--project",
            "p2",
            "--local",
            "--parent-dir",
            "/w",
            "--repo-url",
            "https://x.test/r.git",
        ],
    );
    assert_eq!(
        calls_,
        calls(
            json!([["project.setup", { "projectId": "p2", "origin": { "repoCloneUrl": "https://x.test/r.git" }, "mode": { "kind": "clone", "parentDir": "/w" } }]])
        )
    );
    assert_eq!(
        error(
            &rig,
            &["projects", "setup", "p9", "--local", "--parent-dir", "/w"]
        ),
        "Error: Host host-golden doesn't have project p9\nHint: Pass --repo-url <url> (and --name <name>) so the host knows what to set up.\n"
    );

    let listed = json!(["workspaceCreation.listProjectWorktrees", { "projectId": PROJECT }]);
    assert_eq!(
        error(
            &rig,
            &[
                "worktrees",
                "open",
                "--project",
                PROJECT,
                "--branch",
                "main"
            ]
        ),
        "Error: /work/golden is the project's main checkout, not a linked worktree\nHint: Use: organon workspaces create --project <id> --checkout local\n"
    );
    let (calls_, data, text) = both(
        &rig,
        &[
            "worktrees",
            "open",
            "--project",
            PROJECT,
            "--local",
            "--path",
            "/work/golden/fix-tests/",
            "--run-setup",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            listed,
            ["workspaces.create", { "projectId": PROJECT, "branch": "fix-tests", "worktreePath": "/work/golden/fix-tests", "runSetup": true }],
        ]))
    );
    assert_eq!(data["alreadyExists"], false);
    assert_eq!(data["url"], format!("organon://v2-workspace/{NEW_WS}"));
    assert_eq!(
        text,
        format!(
            "Opened worktree fix-tests as workspace \"wt\" on host host-golden\nhttp://127.0.0.1:4890/workspaces/{NEW_WS}\n"
        )
    );
    // Every worktree here is the main checkout or a workspace already.
    let (calls_, data, text) = both(&rig, &["worktrees", "open", "--project", PROJECT, "--all"]);
    assert_eq!(calls_, calls(json!([listed])));
    assert_eq!(
        data,
        json!({ "opened": [], "alreadyExisted": [], "failed": [] })
    );
    assert_eq!(
        text,
        "No worktrees to open on host host-golden: each one is the main checkout or already a workspace\n"
    );

    let (calls_, data, text) = both(
        &rig,
        &[
            "ws",
            "create",
            "--project",
            PROJECT,
            "--name",
            "wt",
            "--branch",
            "feat/x",
            "--tag",
            "a",
            "--tag",
            "b",
            "--agent",
            "claude",
            "--prompt",
            "go",
            "--skip-branch-prefix",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([["workspaces.create", {
            "projectId": PROJECT, "name": "wt", "branch": "feat/x", "skipBranchPrefix": true,
            "agents": [{ "agent": "claude", "prompt": "go" }], "tags": ["a", "b"],
        }]]))
    );
    assert_eq!(
        data["webUrl"],
        format!("http://127.0.0.1:4890/workspaces/{NEW_WS}")
    );
    assert_eq!(
        text,
        format!(
            "Created workspace \"wt\" on host host-golden\nhttp://127.0.0.1:4890/workspaces/{NEW_WS}\n"
        )
    );
    let (calls_, _, _) = both(
        &rig,
        &[
            "ws",
            "create",
            "--project",
            PROJECT,
            "--name",
            "here",
            "--checkout",
            "local",
        ],
    );
    assert_eq!(
        calls_,
        calls(
            json!([["workspaces.createLocal", { "projectId": PROJECT, "name": "here", "checkout": "local" }]])
        )
    );
    let (calls_, _, text) = both(&rig, &["ws", "create", "--session", "--command", "ls"]);
    assert_eq!(
        calls_,
        calls(json!([["workspaces.createSession", { "command": "ls" }]]))
    );
    assert!(text.starts_with("Created session \"wt\" on host host-golden\n"));
    assert_eq!(
        error(&rig, &["ws", "create", "--session", "--branch", "x"]),
        "Error: --branch requires --project\nHint: Sessions are project-less scratch folders with no git branch semantics\n"
    );
    assert_eq!(
        error(&rig, &["ws", "create", "--project", PROJECT, "--name", "n"]),
        "Error: Specify --branch, --pr, --task, or --checkout local\nHint: Use --branch <name>, --pr <number>, --task <id>, or --checkout local\n"
    );

    let (calls_, data, text) = both(
        &rig,
        &[
            "ws",
            "update",
            WORKSPACE,
            "--name",
            "renamed",
            "--clear-task",
            "--clear-tags",
        ],
    );
    assert_eq!(
        calls_,
        calls(
            json!([["workspace.update", { "id": WORKSPACE, "name": "renamed", "taskId": null, "tags": [] }]])
        )
    );
    assert_eq!(data["name"], "renamed");
    assert_eq!(text, format!("Updated workspace {WORKSPACE}\n"));
    assert_eq!(
        error(&rig, &["ws", "update", WORKSPACE]),
        "Error: No fields to update\nHint: Pass --name, --task-id, --clear-task, --tag, or --clear-tags\n"
    );

    let (calls_, data, text) = both(&rig, &["ws", "delete", WORKSPACE, NEW_WS]);
    assert_eq!(
        calls_,
        calls(
            json!([["workspace.delete", { "id": WORKSPACE }], ["workspace.delete", { "id": NEW_WS }]])
        )
    );
    assert_eq!(
        data,
        json!({ "deleted": [WORKSPACE, NEW_WS], "notFound": [], "failed": [], "warnings": [] })
    );
    assert_eq!(
        text,
        format!("Archived workspace {WORKSPACE}\nArchived workspace {NEW_WS}\n")
    );

    let (calls_, data, text) = both(&rig, &["ws", "open", WORKSPACE, "--print"]);
    assert_eq!(calls_, calls(json!([ws_list()])));
    assert_eq!(data["name"], "fix-tests");
    assert_eq!(text, format!("organon://v2-workspace/{WORKSPACE}\n"));
    assert_eq!(*rig.unknown.lock().unwrap(), Default::default());
}

/// A host before `found` says nothing of a missing id; its `workspace.get` does.
#[test]
fn a_host_before_found_is_asked_for_the_row() {
    let mut answers = answers("Stop");
    answers["workspace.delete"] = wire(json!({ "warnings": ["branch kept"] }));
    let rig = Rig::new(answers, &["workspace.get"]);
    let (code, out, err) = rig.run(&["ws", "archive", WORKSPACE, "--json"], &[]);
    assert_eq!(code, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({ "deleted": [], "notFound": [WORKSPACE], "failed": [], "warnings": [] })
    );
    assert_eq!(
        err,
        format!(
            "Error: Not found: no workspace {WORKSPACE} on host host-golden\nHint: Pass full workspace IDs (organon workspaces list), and --host <id> for a workspace on another machine\n"
        )
    );
    assert_eq!(
        rig.host_calls(),
        calls(
            json!([["workspace.delete", { "id": WORKSPACE }], ["workspace.get", { "id": WORKSPACE }]])
        )
    );
}

#[test]
fn sessions() {
    let rig = Rig::new(answers("Stop"), &[]);
    let session = |id: &str| json!({ "workspaceId": WORKSPACE, "sessionId": id });
    let (calls_, data, text) = both(
        &rig,
        &[
            "sessions", "create", WS[0], WS[1], "--agent", "claude", "--prompt", "hi", "--mode",
            "plan",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["sessions.create", { "workspaceId": WORKSPACE, "agent": "claude", "prompt": "hi", "mode": "plan" }],
            ["panes.newTab", session("session-2")],
        ]))
    );
    assert_eq!(
        data,
        json!({ "sessionId": "session-2", "label": "Claude", "openedInDesktop": true })
    );
    assert_eq!(
        text,
        format!(
            "Started Claude chat session session-2 in workspace {WORKSPACE}, opened in a desktop tab\n"
        )
    );

    let (calls_, _, text) = both(
        &rig,
        &[
            "sessions",
            "import",
            WS[0],
            WS[1],
            "--agent",
            "claude",
            "--native-session",
            "n-1",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["sessions.create", { "workspaceId": WORKSPACE, "agent": "claude", "resumeSessionId": "n-1" }],
            ["panes.newTab", session("session-2")],
        ]))
    );
    assert!(text.starts_with("Imported Claude session n-1 as chat session session-2 in workspace"));

    let (calls_, data, _) = both(
        &rig,
        &["sessions", "close", WS[0], WS[1], "--session", "session-1"],
    );
    assert_eq!(
        calls_,
        calls(json!([ws_list(), ["sessions.close", session("session-1")]]))
    );
    assert_eq!(data, json!({ "sessionId": "session-1", "closed": true }));

    let (calls_, data, text) = both(
        &rig,
        &[
            "sessions",
            "open",
            WS[0],
            WS[1],
            "--session",
            "session-1",
            "--print",
        ],
    );
    assert_eq!(
        calls_,
        calls(json!([ws_list(), ["sessions.get", session("session-1")]]))
    );
    let url = format!("organon://v2-workspace/{WORKSPACE}?sessionId=session-1");
    assert_eq!(
        data,
        json!({ "workspaceId": WORKSPACE, "sessionId": "session-1", "url": url })
    );
    assert_eq!(text, format!("{url}\n"));

    let (calls_, _, text) = both(
        &rig,
        &["sessions", "resume", WS[0], WS[1], "--session", "session-1"],
    );
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["sessions.resume", session("session-1")],
            ["panes.newTab", session("session-1")]
        ]))
    );
    assert!(text.starts_with("Resumed Claude chat session session-1"));

    let (calls_, data, text) = both(
        &rig,
        &[
            "sessions",
            "send",
            WS[0],
            WS[1],
            "--session",
            "session-1",
            "--prompt",
            "more",
        ],
    );
    let mut sent = session("session-1");
    sent["prompt"] = json!("more");
    assert_eq!(
        calls_,
        calls(json!([
            ws_list(),
            ["sessions.resume", session("session-1")],
            ["sessions.send", sent]
        ]))
    );
    assert_eq!(
        data,
        json!({ "itemId": "item-1", "queued": false, "sessionId": "session-1" })
    );
    assert_eq!(text, "Sent prompt item-1 to session session-1\n");
    assert_eq!(
        error(
            &rig,
            &[
                "sessions",
                "send",
                WS[0],
                WS[1],
                "--session",
                "s",
                "--prompt",
                " "
            ]
        ),
        "Error: Missing --prompt\nHint: Pass a non-empty --prompt to send to the chat session\n"
    );
    assert_eq!(*rig.unknown.lock().unwrap(), Default::default());
}

#[test]
fn a_desktop_that_cannot_open_the_tab_is_noted() {
    let rig = Rig::new(answers("Stop"), &["panes.newTab"]);
    let (code, out, err) = rig.run(
        &["sessions", "resume", WS[0], WS[1], "--session", "session-1"],
        &[],
    );
    // An old host without `panes` is expected, so nothing goes to stderr.
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.ends_with(". No desktop tab was opened yet; the Organon desktop app adds one when it shows this workspace\n"));
}

#[test]
fn a_hung_host_call_cannot_outlast_the_timeout_or_ctrl_c() {
    let mut hung = answers("Stop");
    hung["terminalAgents.listByWorkspace"] = json!("<hang>");
    hung["terminal.snapshot"] = json!("<hang>");
    let rig = Rig::new(hung, &[]);
    let timed_out =
        "Error: The host did not answer before the timeout\nHint: Check it with `organon status`\n";
    for argv in [
        &[
            "agents",
            "wait",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--timeout",
            "1",
        ][..],
        &[
            "terminals",
            "wait",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--match",
            "x",
            "--timeout",
            "1",
        ],
    ] {
        let started = std::time::Instant::now();
        assert_eq!(error(&rig, argv), timed_out, "{argv:?}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{argv:?}"
        );
    }

    // Ctrl+C during the hung call stops the wait instead of being swallowed.
    let child = rig
        .command(&["agents", "wait", WS[0], WS[1], "--terminal", "term-1"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let pid = child.id().to_string();
    assert!(
        std::process::Command::new("/bin/kill")
            .args(["-INT", &pid])
            .status()
            .unwrap()
            .success()
    );
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        (
            out.status.code(),
            String::from_utf8(out.stderr).unwrap().as_str()
        ),
        (Some(1), "Error: Stopped waiting\n")
    );
    rig.host_calls();
}

#[test]
fn a_huge_timeout_waits_without_a_deadline() {
    let rig = Rig::new(answers("Stop"), &[]);
    let (code, out, err) = rig.run(
        &[
            "agents",
            "wait",
            WS[0],
            WS[1],
            "--terminal",
            "term-1",
            "--timeout",
            "1e300",
        ],
        &[],
    );
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "Agent in terminal term-1 is idle\n");
}
