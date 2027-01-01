//! The host read commands of the built binary against the golden rig (tests/common).

mod common;

use std::collections::BTreeSet;

use common::{Rig, WORKSPACE, golden, wire};
use serde_json::{Value, json};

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
    "browser.list",
    "worktrees.list",
    "skills.library.list",
    "skills.list",
];

fn calls(rows: Value) -> Vec<(String, Value)> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|c| (c[0].as_str().unwrap().to_owned(), c[1].clone()))
        .collect()
}

/// The host calls, with their inputs, each case's TS command makes (sorted).
fn expected_calls(name: &str) -> Vec<(String, Value)> {
    const U: &str = "<undefined>";
    let ws = json!({ "workspaceId": WORKSPACE });
    let rows = match name {
        "projects.list" => json!([["project.list", U]]),
        "workspaces.list" | "workspaces.list.default-host" | "workspaces.get" => {
            json!([["workspace.list", U]])
        }
        "terminals.list" => json!([["terminal.list", ws], ["workspace.list", U]]),
        "terminals.read" => json!([
            ["terminal.snapshot", { "terminalId": "term-1", "workspaceId": WORKSPACE }],
            ["workspace.list", U],
        ]),
        "agents.list" => json!([["settings.agentConfigs.list", U]]),
        "sessions.list" => json!([["sessions.list", ws], ["workspace.list", U]]),
        "panes.list" => json!([["panes.list", ws]]),
        "snapshot" => json!([
            ["panes.list", ws],
            ["terminal.list", U],
            ["terminalAgents.list", U],
            ["workspace.list", U],
        ]),
        "browser.list" => json!([["browser.list", ws]]),
        "worktrees.list" => json!([[
            "workspaceCreation.listProjectWorktrees",
            { "projectId": "00000000-0000-4000-8000-000000000003" },
        ]]),
        "skills.library.list" => json!([["skillLibrary.list", U]]),
        "skills.list" => json!([]),
        other => panic!("no expected calls for {other}"),
    };
    calls(rows)
}

#[test]
fn read_commands_print_what_the_ts_cli_printed() {
    let rig = Rig::new(json!({}), &[]);
    let results: Value = serde_json::from_str(&golden("results.json")).unwrap();
    for name in CASES {
        for file in [
            format!("commands/{name}.json"),
            format!("commands/{name}.txt"),
        ] {
            // `skills list` has only a JSON golden.
            if file == "commands/skills.list.txt" {
                continue;
            }
            let case = &results[&file];
            let argv: Vec<&str> = case["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let (code, stdout, stderr) = rig.run(&argv, &[]);
            let calls = rig.host_calls();
            if std::env::var_os("PRINT_CALLS").is_some() {
                eprintln!("{name}: {}", serde_json::to_string(&calls).unwrap());
            }
            if std::env::var_os("PRINT_CALLS").is_none() {
                assert_eq!(calls, expected_calls(name), "calls of {file}");
            }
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
    assert_eq!(
        rig.host_calls(),
        calls(json!([
            ["terminal.hasRunningProcess", { "workspaceId": WORKSPACE, "terminalId": "term-1" }],
            ["terminal.hasRunningProcess", { "workspaceId": WORKSPACE, "terminalId": "term-9" }],
            ["terminal.list", { "workspaceId": WORKSPACE }],
            ["terminal.list", { "workspaceId": WORKSPACE }],
            ["terminalAgents.get", { "workspaceId": WORKSPACE, "terminalId": "term-9" }],
            ["terminalAgents.listByWorkspace", { "workspaceId": WORKSPACE }],
            ["terminalAgents.listByWorkspace", { "workspaceId": WORKSPACE }],
            ["workspace.list", "<undefined>"],
            ["workspace.list", "<undefined>"],
        ])),
        "explain"
    );

    let (_, out, _) = rig.run(
        &["agents", "read", ws[0], ws[1], "--terminal", "term-1"],
        &[],
    );
    assert_eq!(out, "hello from claude\n");
    assert_eq!(
        rig.host_calls(),
        calls(json!([
            ["terminalAgents.transcript", { "workspaceId": WORKSPACE, "terminalId": "term-1" }],
            ["workspace.list", "<undefined>"],
        ])),
        "agents.read"
    );
    let (_, out, _) = rig.run(&["sessions", "read", ws[0], ws[1], "--session", "s1"], &[]);
    assert_eq!(out, "[agent] done\n");
    assert_eq!(
        rig.host_calls(),
        calls(json!([
            ["sessions.read", { "workspaceId": WORKSPACE, "sessionId": "s1" }],
            ["workspace.list", "<undefined>"],
        ])),
        "sessions.read"
    );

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
    assert_eq!(
        rig.host_calls(),
        calls(json!([["notifications.show", {
            "title": "Built", "sound": false,
            "target": { "workspaceId": WORKSPACE, "terminalId": "term-1" },
        }]])),
        "notifications.show"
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
