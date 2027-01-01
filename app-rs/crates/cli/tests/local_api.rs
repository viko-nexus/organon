//! The local-API commands of the built binary (auth, organization, hosts, automations) against
//! the golden rig (tests/common): the goldens where step 30-2 made one, and the TS commands' own
//! inputs and outputs elsewhere.

mod common;

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;

use common::{ORG, Rig, WORKSPACE, golden, wire};
use serde_json::{Value, json};

const PROJECT: &str = "00000000-0000-4000-8000-000000000003";
const U: &str = "<undefined>";

fn calls(rows: Value) -> Vec<(String, Value)> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|c| (c[0].as_str().unwrap().to_owned(), c[1].clone()))
        .collect()
}

#[test]
fn local_api_reads_print_what_the_ts_cli_printed() {
    let rig = Rig::new(json!({}), &[]);
    let results: Value = serde_json::from_str(&golden("results.json")).unwrap();
    let cases = [
        (
            "auth.whoami",
            json!([["user.me", U], ["user.myOrganization", U]]),
        ),
        (
            "organization.list",
            json!([["user.myOrganizations", U], ["user.myOrganization", U]]),
        ),
        (
            "organization.members.list",
            json!([["organization.listMembers", U]]),
        ),
        (
            "hosts.list",
            json!([["user.myOrganizations", U], ["host.list", { "organizationId": ORG }]]),
        ),
        ("automations.list", json!([["automation.list", {}]])),
    ];
    for (name, expected) in cases {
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
            assert_eq!(rig.api_calls(), calls(expected.clone()), "calls of {file}");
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
fn auth_and_organization_without_a_golden() {
    let rig = Rig::new(
        json!({ "api:host.list": wire(json!([
            { "id": "host-golden", "name": "this-mac", "online": false },
            { "id": "h2", "name": "other", "online": false },
        ])) }),
        &[],
    );
    let config = rig.home().join(".organon/config.json");
    let read_config = || std::fs::read_to_string(&config).unwrap();

    assert_eq!(
        rig.run(&["auth", "mcp-headers"], &[]),
        (
            0,
            format!(
                "{{\"Authorization\":\"Bearer sk_live_golden\",\"x-organon-organization-id\":\"{ORG}\"}}\n"
            ),
            String::new()
        )
    );
    assert_eq!(rig.api_calls(), []);

    assert_eq!(
        rig.run(&["org", "switch", "golden"], &[]),
        (0, "Switched to Golden Org\n".into(), String::new())
    );
    assert_eq!(
        read_config(),
        format!("{{\n  \"organizationId\": \"{ORG}\"\n}}")
    );
    assert_eq!(
        std::fs::metadata(&config).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        rig.run(&["organization", "switch", "nope"], &[]),
        (
            1,
            String::new(),
            "Error: Organization not found: nope\nHint: Run: organon organization list\n".into()
        )
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            ["user.myOrganizations", U],
            ["user.myOrganizations", U]
        ]))
    );

    std::fs::write(
        &config,
        r#"{"apiKey":"sk_live_stored","organizationId":"o","auth":{"accessToken":"old"}}"#,
    )
    .unwrap();
    assert_eq!(
        rig.run(&["auth", "logout"], &[("ORGANON_API_KEY", "")]),
        (0, "Logged out.\n".into(), String::new())
    );
    assert_eq!(read_config(), "{\n  \"organizationId\": \"o\"\n}");
    assert_eq!(
        rig.run(&["auth", "whoami"], &[("ORGANON_API_KEY", "")]),
        (
            1,
            String::new(),
            "Error: Not logged in\nHint: Run it in an Organon terminal, or set ORGANON_API_KEY\n"
                .into()
        )
    );

    let (code, out, _) = rig.run(&["organization", "members", "list", "-s", "NOBODY"], &[]);
    assert_eq!((code, out.as_str()), (0, "No results.\n"));
    let (_, out, _) = rig.run(
        &[
            "organization",
            "members",
            "list",
            "--search",
            "GOLDEN@",
            "--limit",
            "1",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!([{ "id": "00000000-0000-4000-8000-000000000002", "name": "Golden User",
            "email": "golden@example.test", "image": null, "role": "owner" }])
    );

    let (_, out, _) = rig.run(&["hosts", "list"], &[]);
    assert_eq!(
        out,
        "NAME      ONLINE  ID         \nthis-mac  local   host-golden\nother     no      h2         \n"
    );
    assert_eq!(*rig.unknown.lock().unwrap(), BTreeSet::new());
}

fn automation_rig() -> Rig {
    Rig::new(
        json!({
            "api:automation.get": wire(json!({ "id": "a1", "name": "Morning" })),
            "api:automation.listRuns": wire(json!([{ "id": "r1", "status": "dispatched",
                "scheduledFor": "2026-01-02T09:00:00.000Z", "dispatchedAt": null, "hostId": null }])),
            "api:automation.runNow": wire(json!({ "runId": "r9" })),
            "api:automation.setEnabled": wire(json!({ "id": "a1", "enabled": true,
                "nextRunAt": "2026-01-02T09:00:00.000Z", "timezone": "America/New_York" })),
            "api:automation.archive": wire(Value::Null),
            "api:automation.unarchive": wire(Value::Null),
            "api:automation.deleteArchived": wire(Value::Null),
            "api:automation.getPrompt": wire(json!({ "prompt": "# Review\n" })),
            "api:automation.setPrompt": wire(json!({ "id": "a1", "name": "Morning" })),
            "api:automation.create": wire(json!({ "id": "a2", "name": "New",
                "nextRunAt": "2026-01-05T14:00:00.000Z", "timezone": "UTC" })),
            "api:automation.update": wire(json!({ "id": "a1", "name": "Renamed" })),
            "api:integration.connectionStatus": wire(json!({})),
        }),
        &[],
    )
}

fn ok(out: &str) -> (i32, String, String) {
    (0, out.to_owned(), String::new())
}

fn refused(message: &str) -> (i32, String, String) {
    (1, String::new(), format!("Error: {message}\n"))
}

#[test]
fn automation_commands_send_and_print_what_the_ts_cli_does() {
    let rig = automation_rig();
    let id = json!({ "id": "a1" });

    let (code, out, _) = rig.run(&["automations", "get", "a1"], &[]);
    assert_eq!(
        (code, out.as_str()),
        (0, "{\n  \"id\": \"a1\",\n  \"name\": \"Morning\"\n}\n")
    );
    assert_eq!(rig.api_calls(), calls(json!([["automation.get", id]])));

    let (_, out, _) = rig.run(&["automations", "logs", "a1"], &[]);
    let line = |cells: [&str; 5]| {
        format!(
            "{:<6}  {:<10}  {:<26}  {:<10}  {:<4}",
            cells[0], cells[1], cells[2], cells[3], cells[4]
        )
    };
    assert_eq!(
        out,
        format!(
            "{}\n{}\n",
            line(["RUN ID", "STATUS", "SCHEDULED", "DISPATCHED", "HOST"]),
            line(["r1", "dispatched", "Jan 2, 2026 at 9:00 AM UTC", "—", "—"])
        )
    );
    rig.run(&["auto", "logs", "a1", "--limit", "5"], &[]);
    assert_eq!(
        rig.run(&["automations", "logs", "a1", "--limit", "0"], &[]),
        refused("--limit: value 0 is below minimum 1")
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            ["automation.listRuns", { "automationId": "a1", "limit": 20 }],
            ["automation.listRuns", { "automationId": "a1", "limit": 5 }],
        ]))
    );

    assert_eq!(
        rig.run(&["automations", "run", "a1"], &[]),
        ok("Dispatched automation a1. Run id: r9\n")
    );
    assert_eq!(
        rig.run(&["automations", "pause", "a1"], &[]),
        ok("Paused automation a1\n")
    );
    assert_eq!(
        rig.run(&["automations", "resume", "a1"], &[]),
        ok("Resumed automation a1. Next run: Jan 2, 2026 at 4:00 AM EST\n")
    );
    assert_eq!(
        rig.run(&["automations", "archive", "a1"], &[]),
        ok("Archived automation a1\n")
    );
    assert_eq!(
        rig.run(&["automations", "restore", "a1"], &[]),
        ok("Restored automation a1 (paused)\n")
    );
    assert_eq!(
        rig.run(&["automations", "delete", "a1", "--json"], &[]),
        ok("{\n  \"ok\": true\n}\n")
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            ["automation.runNow", id],
            ["automation.setEnabled", { "id": "a1", "enabled": false }],
            ["automation.setEnabled", { "id": "a1", "enabled": true }],
            ["automation.archive", id],
            ["automation.unarchive", id],
            ["automation.deleteArchived", id],
        ]))
    );

    assert_eq!(
        rig.run(&["automations", "prompt", "get", "a1"], &[]),
        ok("# Review\n")
    );
    assert_eq!(
        rig.run(&["automations", "prompt", "get", "a1", "--quiet"], &[]),
        ok("# Review\n")
    );
    let as_json = ok("{\n  \"id\": \"a1\",\n  \"prompt\": \"# Review\\n\"\n}\n");
    assert_eq!(
        rig.run(&["automations", "prompt", "get", "a1", "--json"], &[]),
        as_json
    );
    assert_eq!(
        rig.run(
            &["automations", "prompt", "get", "a1"],
            &[("CLAUDECODE", "1")]
        ),
        as_json
    );
    let file = rig.dir.path().join("prompt.md");
    std::fs::write(&file, "Body → text").unwrap();
    let path = file.to_str().unwrap();
    assert_eq!(
        rig.run(
            &["automations", "prompt", "set", "a1", "--from-file", path],
            &[]
        ),
        ok("Updated prompt for \"Morning\" (11 chars).\n")
    );
    // Invalid UTF-8 decodes as `readFileSync(path, "utf-8")` decodes it.
    std::fs::write(&file, b"ok \xff").unwrap();
    assert_eq!(
        rig.run(
            &["automations", "prompt", "set", "a1", "--from-file", path],
            &[]
        ),
        ok("Updated prompt for \"Morning\" (4 chars).\n")
    );
    assert_eq!(
        rig.run(
            &["automations", "prompt", "set", "a1", "--from-file", "-"],
            &[]
        ),
        refused("Refusing to write an empty prompt.")
    );
    assert_eq!(
        rig.run(
            &[
                "automations",
                "prompt",
                "set",
                "a1",
                "--from-file",
                "/nope.md"
            ],
            &[]
        ),
        refused("ENOENT: no such file or directory, open '/nope.md'")
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            ["automation.getPrompt", id],
            ["automation.getPrompt", id],
            ["automation.getPrompt", id],
            ["automation.getPrompt", id],
            ["automation.setPrompt", { "id": "a1", "prompt": "Body → text" }],
            ["automation.setPrompt", { "id": "a1", "prompt": "ok \u{FFFD}" }],
        ]))
    );
    assert_eq!(*rig.unknown.lock().unwrap(), BTreeSet::new());
}

#[test]
fn automations_create_checks_its_target_and_triggers_first() {
    let rig = automation_rig();
    let hosts = json!(["host.list", { "organizationId": ORG }]);

    assert_eq!(
        rig.run(
            &[
                "automations",
                "create",
                "--name",
                "New",
                "--prompt",
                "Hi",
                "--rrule",
                "FREQ=DAILY",
                "--project",
                PROJECT,
                "--local",
                "--tag",
                "a",
                "--tag",
                "b",
                "--group",
                "g",
                "--timezone",
                "UTC",
                "--dtstart",
                "2026-01-05T09:00:00+02:00",
                "--no-continue-session"
            ],
            &[],
        ),
        ok("Created automation \"New\" (a2)\nNext run: Jan 5, 2026 at 2:00 PM UTC\n")
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            hosts,
            ["automation.create", {
                "name": "New", "prompt": "Hi", "agent": "claude", "targetHostId": "host-golden",
                "v2ProjectId": PROJECT, "continueAgentSession": false, "rrule": "FREQ=DAILY",
                "dtstart": "2026-01-05T07:00:00.000Z", "timezone": "UTC", "tags": ["a", "b"],
                "group": "g",
            }],
        ]))
    );
    rig.run(
        &[
            "automations",
            "create",
            "--name",
            "W",
            "--prompt",
            "Hi",
            "--rrule",
            "R",
            "--workspace",
            WORKSPACE,
        ],
        &[],
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            hosts,
            ["automation.create", {
                "name": "W", "prompt": "Hi", "agent": "claude", "targetHostId": "host-golden",
                "v2ProjectId": PROJECT, "v2WorkspaceId": WORKSPACE, "rrule": "R",
                "timezone": "UTC",
            }],
        ]))
    );

    rig.run(
        &[
            "automations",
            "create",
            "--name",
            "W",
            "--prompt",
            "Hi",
            "--rrule",
            "R",
            "--workspace",
            WORKSPACE,
            "--project",
            PROJECT,
        ],
        &[],
    );
    assert_eq!(rig.host_calls(), calls(json!([["workspace.list", U]])));
    rig.run(
        &[
            "automations",
            "create",
            "--name",
            "P",
            "--prompt",
            "Hi",
            "--rrule",
            "R",
            "--project",
            PROJECT,
        ],
        &[],
    );
    assert_eq!(rig.host_calls(), calls(json!([["project.list", U]])));

    let create = |extra: &[&str]| {
        let mut argv = vec!["automations", "create", "--name", "N"];
        argv.extend_from_slice(extra);
        rig.run(&argv, &[])
    };
    assert_eq!(
        create(&["--rrule", "R"]),
        refused("Provide --prompt <text> or --prompt-file <path>")
    );
    assert_eq!(
        create(&["--prompt", "Hi"]),
        (1, String::new(), "Error: An automation needs something to fire it\nHint: Pass --rrule <RRULE> for a schedule, or --triggers-file <path> for event triggers\n".into())
    );
    assert_eq!(
        create(&["--prompt", "Hi", "--triggers", "[]", "--triggers-file", "f"]).2,
        "Error: Pass either --triggers or --triggers-file, not both\nHint: A trigger write replaces the whole set, so the one that lost would have silently deleted its triggers.\n"
    );
    assert_eq!(
        create(&["--prompt", "Hi", "--triggers", "{}"])
            .2
            .lines()
            .next()
            .unwrap(),
        "Error: The trigger set must be a JSON array"
    );
    assert_eq!(rig.api_calls(), []);
    assert_eq!(
        create(&["--prompt", "Hi", "--rrule", "R", "--host", "other"]),
        (1, String::new(), "Error: Host other is not registered in this organization\nHint: Run: organon hosts list\n".into())
    );
    assert_eq!(
        create(&["--prompt", "Hi", "--rrule", "R", "--project", "p-9"]),
        (1, String::new(), "Error: Project p-9 is not set up on host host-golden\nHint: Run: organon projects list\n".into())
    );
    assert_eq!(
        create(&[
            "--prompt",
            "Hi",
            "--workspace",
            WORKSPACE,
            "--project",
            "p-9",
            "--rrule",
            "R"
        ]),
        (
            1,
            String::new(),
            format!(
                "Error: --project does not match the workspace's project\nHint: Workspace {WORKSPACE} belongs to project {PROJECT}\n"
            )
        )
    );
    assert_eq!(
        create(&["--prompt", "Hi", "--triggers", r#"[{"config":{"kind":"slack"}}]"#]),
        (1, String::new(), "Error: These triggers would never fire: you have not connected Slack\nHint: Connect Slack in Settings → Integrations. Then run this command again.\n".into())
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            hosts, hosts, hosts, hosts,
            ["integration.connectionStatus", { "organizationId": ORG }],
        ]))
    );
    assert_eq!(
        rig.run(
            &[
                "automations",
                "create",
                "--name",
                "N",
                "--prompt",
                "Hi",
                "--rrule",
                "R"
            ],
            &[("ORGANON_ORGANIZATION_ID", "")]
        ),
        (
            1,
            String::new(),
            "Error: No active organization\nHint: Run: organon organization switch <id-or-slug>\n"
                .into()
        )
    );
}

#[test]
fn automations_update_refuses_before_it_writes() {
    let rig = automation_rig();
    assert_eq!(
        rig.run(
            &[
                "automations",
                "update",
                "a1",
                "--name",
                "Renamed",
                "--enabled",
                "--session",
                "--clear-tags",
                "--clear-group",
                "--local"
            ],
            &[]
        ),
        ok("Updated automation \"Renamed\"\n")
    );
    rig.run(
        &[
            "automations",
            "update",
            "a1",
            "--no-enabled",
            "--project",
            PROJECT,
        ],
        &[],
    );
    rig.run(
        &[
            "automations",
            "update",
            "a1",
            "--tag",
            "x",
            "--group",
            "g",
            "--timezone",
            "UTC",
        ],
        &[],
    );
    assert_eq!(
        rig.api_calls(),
        calls(json!([
            ["automation.setEnabled", { "id": "a1", "enabled": true }],
            ["automation.update", { "id": "a1", "name": "Renamed", "targetHostId": "host-golden",
                "v2ProjectId": null, "v2WorkspaceId": null, "tags": [], "group": null }],
            ["host.list", { "organizationId": ORG }],
            ["automation.setEnabled", { "id": "a1", "enabled": false }],
            ["automation.update", { "id": "a1", "v2ProjectId": PROJECT, "targetHostId": "host-golden" }],
            ["automation.update", { "id": "a1", "timezone": "UTC", "tags": ["x"], "group": "g" }],
        ]))
    );
    for (argv, message) in [
        (
            &["--session", "--project", "p"][..],
            "Error: --session cannot be combined with --project or --workspace\n",
        ),
        (
            &["--tag", "x", "--clear-tags"][..],
            "Error: Cannot combine --tag and --clear-tags\nHint: Pass one or the other\n",
        ),
        (
            &["--group", "g", "--clear-group"][..],
            "Error: Cannot combine --group and --clear-group\nHint: Pass one or the other\n",
        ),
        (
            &["--rrule", "R", "--triggers", "[]"][..],
            "Error: Pass a schedule either as --rrule or inside the trigger set, not both\nHint: The server refuses the combination; add a schedule trigger to the set instead.\n",
        ),
        (
            &["--host", "h", "--local"][..],
            "Error: Pass either --host or --local, not both\nHint: Use --local for this machine, --host <id> for a specific host.\n",
        ),
    ] {
        let mut full = vec!["automations", "update", "a1", "--enabled"];
        full.extend_from_slice(argv);
        assert_eq!(rig.run(&full, &[]), (1, String::new(), message.to_owned()));
    }
    assert_eq!(rig.api_calls(), []);
    assert_eq!(*rig.unknown.lock().unwrap(), BTreeSet::new());
}
