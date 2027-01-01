//! The commands that work on this machine's files (settings, scripts, settings theme, config,
//! completion) against a throwaway home: a local.db built from the desktop's own migrations, an
//! app-state.json, and a stub in place of the desktop's notifications server.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::{ORG, Rig, golden};
use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use serde_json::{Value, json};

const U: &str = "<undefined>";
const PROJECT: &str = "00000000-0000-4000-8000-000000000003";
const REFRESHED: &str = "The running desktop app refreshed immediately.";
const NOT_REFRESHED: &str =
    "It will apply when the desktop app opens or refocuses with this organization active.";

fn migrations() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/local-db/drizzle")
}

/// local.db as the desktop leaves it: every migration in journal order.
fn local_db(app_home: &Path) -> Connection {
    std::fs::create_dir_all(app_home).unwrap();
    let db = Connection::open(app_home.join("local.db")).unwrap();
    // The desktop's own (local-db/index.ts); the migrations only call them on existing rows.
    let flags = FunctionFlags::SQLITE_UTF8;
    db.create_scalar_function("uuid_v4", 0, flags, |_| {
        Ok(format!("00000000-0000-4000-8000-{:012}", 0))
    })
    .unwrap();
    db.create_scalar_function(
        "uuid_is_valid_v4",
        1,
        flags | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let text = ctx
                .get::<Option<String>>(0)
                .unwrap_or(None)
                .unwrap_or_default();
            let hex = |s: &str| s.chars().all(|c| c.is_ascii_hexdigit());
            let parts: Vec<&str> = text.split('-').collect();
            let v4 = parts.len() == 5
                && parts
                    .iter()
                    .zip([8, 4, 4, 4, 12])
                    .all(|(p, n)| p.len() == n && hex(p))
                && parts[2].starts_with('4');
            Ok(i64::from(v4))
        },
    )
    .unwrap();
    let journal: Value = serde_json::from_str(
        &std::fs::read_to_string(migrations().join("meta/_journal.json")).unwrap(),
    )
    .unwrap();
    for entry in journal["entries"].as_array().unwrap() {
        let tag = entry["tag"].as_str().unwrap();
        let sql = std::fs::read_to_string(migrations().join(format!("{tag}.sql"))).unwrap();
        for statement in sql.split("--> statement-breakpoint") {
            db.execute_batch(statement)
                .unwrap_or_else(|e| panic!("{tag}: {e}"));
        }
    }
    db
}

/// The desktop's `/settings-changed` endpoint: answers `status`, counts the nudges.
fn notifications(status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            seen.lock().unwrap().push(line.trim_end().to_owned());
            let mut rest = String::new();
            while reader.read_line(&mut rest).unwrap() > 2 {
                rest.clear();
            }
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
        }
    });
    (port, hits)
}

fn json_out(stdout: &str) -> Value {
    serde_json::from_str(stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"))
}

fn presets(db: &Connection) -> Value {
    let text: String = db
        .query_row("SELECT terminal_presets FROM settings", [], |r| r.get(0))
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn settings_and_config_print_what_the_ts_cli_printed() {
    let rig = Rig::new(json!({}), &[]);
    let results: Value = serde_json::from_str(&golden("results.json")).unwrap();
    for (file, host) in [
        ("commands/settings.list.json", true),
        ("commands/settings.list.txt", true),
        ("commands/config.check.json", false),
        ("commands/config.check.txt", false),
        ("commands/error.invalid-shell.txt", false),
    ] {
        let case = &results[file];
        let argv: Vec<&str> = case["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        let (code, stdout, stderr) = rig.run(&argv, &[("DESKTOP_NOTIFICATIONS_PORT", "9")]);
        assert_eq!(
            (code, stdout.as_str(), stderr.as_str()),
            (
                case["exitCode"].as_i64().unwrap() as i32,
                golden(file).as_str(),
                case["stderr"].as_str().unwrap()
            ),
            "{file}"
        );
        let expected: Vec<(String, Value)> = if host {
            vec![
                ("settings.branchPrefix.get".into(), json!(U)),
                ("settings.worktreeLocation.get".into(), json!(U)),
            ]
        } else {
            vec![]
        };
        assert_eq!(rig.host_calls(), expected, "{file}");
    }
}

/// The golden's script with the `plugins` group taken out, while the Rust CLI does not have it.
fn without_plugins(script: &str) -> String {
    let mut out = Vec::new();
    let mut in_block = false;
    for line in script.split_inclusive('\n') {
        if in_block {
            in_block = line != "\t\t\t;;\n";
            continue;
        }
        if line.starts_with("\t\t'plugins") && line.ends_with("')\n") {
            in_block = true;
            continue;
        }
        if line.starts_with("\t\t'plugins") || line.starts_with("\t\t\t\tplugins|plugin)") {
            continue;
        }
        if line.starts_with("\t\t'') echo ") {
            out.push(line.replacen(" plugins ", " ", 1));
        } else {
            out.push(line.to_owned());
        }
    }
    let mut text = out.concat();
    if let Some(at) = text.find("'plugins:") {
        let len = text[at..].find("' ").unwrap() + 2;
        text.replace_range(at..at + len, "");
    }
    text
}

#[test]
fn completion_matches_the_ts_cli() {
    let rig = Rig::new(json!({}), &[]);
    let has_plugins = rig.run(&["plugins", "--help"], &[]).0 == 0;
    for shell in ["bash", "zsh"] {
        let golden = golden(&format!("commands/completion.{shell}.txt"));
        let (code, stdout, stderr) = rig.run(&["completion", shell], &[]);
        assert_eq!((code, stderr.as_str()), (0, ""));
        if has_plugins {
            assert_eq!(stdout, golden, "{shell}");
        } else {
            let expected = without_plugins(&golden);
            assert!(
                !expected.contains("'plugins") && !expected.contains(" plugins "),
                "{shell}"
            );
            assert_eq!(stdout, expected, "{shell}");
        }
    }
}

#[test]
fn settings_write_the_row_the_desktop_reads() {
    let rig = Rig::new(
        json!({
            "settings.branchPrefix.set": { "json": { "success": true } },
            "settings.worktreeLocation.set": { "json": { "success": true } },
        }),
        &[],
    );
    let app_home = rig.home().join(".organon");
    let (port, hits) = notifications(200);
    let env = [("DESKTOP_NOTIFICATIONS_PORT", port.as_str())];

    // No local.db: reads fall back to defaults, writes refuse to create it.
    let (code, stdout, _) = rig.run(&["settings", "get", "confirmOnQuit"], &env);
    assert_eq!((code, stdout.as_str()), (0, "true\n"));
    let (code, _, stderr) = rig.run(&["settings", "set", "confirmOnQuit", "false"], &env);
    assert_eq!(
        (code, stderr.as_str()),
        (
            1,
            "Error: Organon local database not found at <organon-home>/local.db\nHint: Launch the Organon desktop app once on this machine first.\n"
        )
    );

    // A legacy row with a non-1 id is the one written.
    let db = local_db(&app_home);
    db.execute(
        "INSERT INTO settings (id, terminal_font_size) VALUES (7, 13)",
        [],
    )
    .unwrap();
    let (code, stdout, _) = rig.run(&["settings", "set", "confirmOnQuit", "NO"], &env);
    assert_eq!(
        (code, stdout),
        (0, format!("Set confirmOnQuit = false. {REFRESHED}\n"))
    );
    let (code, _, _) = rig.run(&["settings", "set", "terminalFontSize", "14.5"], &env);
    assert_eq!(code, 0);
    let row: (i64, i64, f64, i64) = db
        .query_row(
            "SELECT id, confirm_on_quit, terminal_font_size, (SELECT count(*) FROM settings) FROM settings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(row, (7, 0, 14.5, 1));
    let (_, stdout, _) = rig.run(&["settings", "get", "confirmOnQuit", "--json"], &env);
    assert_eq!(json_out(&stdout)["value"], json!(false));
    assert_eq!(json_out(&stdout)["isSet"], json!(true));

    let (code, stdout, _) = rig.run(&["settings", "reset", "confirmOnQuit"], &env);
    assert_eq!(
        (code, stdout),
        (
            0,
            format!("Reset confirmOnQuit to its default (true). {REFRESHED}\n")
        )
    );
    let cleared: Option<i64> = db
        .query_row("SELECT confirm_on_quit FROM settings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cleared, None);
    assert_eq!(hits.lock().unwrap().len(), 3);
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .all(|h| h == "POST /settings-changed HTTP/1.1")
    );

    // Host-wide keys go to the host, and the legacy column keeps up.
    rig.host_calls();
    let (code, stdout, stderr) = rig.run(&["settings", "set", "branchPrefixMode", "custom"], &env);
    assert_eq!(
        (code, stdout),
        (0, format!("Set branchPrefixMode = custom. {REFRESHED}\n")),
        "{stderr}"
    );
    assert_eq!(
        rig.host_calls(),
        vec![
            ("settings.branchPrefix.get".to_owned(), json!(U)),
            (
                "settings.branchPrefix.set".to_owned(),
                json!({ "mode": "custom", "customPrefix": null })
            ),
        ]
    );
    let mode: String = db
        .query_row("SELECT branch_prefix_mode FROM settings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "custom");
    let (code, _, _) = rig.run(&["settings", "set", "worktreeBaseDir", "/w"], &env);
    assert_eq!(code, 0);
    assert_eq!(
        rig.host_calls(),
        vec![(
            "settings.worktreeLocation.set".to_owned(),
            json!({ "path": "/w" })
        )]
    );

    // With no running app the message says when it applies.
    let (code, stdout, _) = rig.run(
        &["settings", "set", "fileOpenMode", "new-tab"],
        &[("DESKTOP_NOTIFICATIONS_PORT", "9")],
    );
    assert_eq!(
        (code, stdout),
        (
            0,
            "Set fileOpenMode = new-tab. The desktop app picks this up the next time its window regains focus (no restart needed).\n".to_owned()
        )
    );
}

#[test]
fn scripts_keep_the_markers_the_desktop_imports_by() {
    let rig = Rig::new(json!({}), &[]);
    let db = local_db(&rig.home().join(".organon"));
    let (port, hits) = notifications(200);
    let env = [("DESKTOP_NOTIFICATIONS_PORT", port.as_str())];
    let run = |argv: &[&str]| rig.run(argv, &env);

    let (code, stdout, _) = run(&[
        "scripts",
        "add",
        "--name",
        " Build ",
        "--command",
        "bun run build",
        "--command",
        " bun test ",
        "--cwd",
        "apps/web",
        "--project",
        PROJECT,
        "--project",
        PROJECT,
        "--workspace-run",
        "--json",
    ]);
    assert_eq!(code, 0, "{stdout}");
    let id = json_out(&stdout)["id"].as_str().unwrap().to_owned();
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
    let stored = json!([{
        "id": id, "name": "Build", "cwd": "apps/web", "commands": ["bun run build", "bun test"],
        "projectIds": [PROJECT], "pinnedToBar": true, "useAsWorkspaceRun": true,
        "executionMode": "new-tab", "cliImportPending": true, "cliTargetOrganizationId": ORG,
    }]);
    assert_eq!(presets(&db).to_string(), stored.to_string());
    let text: String = db
        .query_row("SELECT terminal_presets FROM settings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(text, serde_json::to_string(&stored).unwrap());
    assert_eq!(
        json_out(&stdout),
        json!({
            "id": id, "name": "Build", "cwd": "apps/web", "commands": ["bun run build", "bun test"],
            "projectIds": [PROJECT], "pinnedToBar": true, "useAsWorkspaceRun": true,
            "executionMode": "new-tab", "status": "importing",
        })
    );

    let (_, stdout, _) = run(&[
        "scripts",
        "edit",
        &id,
        "--hidden",
        "--all-projects",
        "--no-workspace-run",
        "--description",
        " d ",
    ]);
    assert_eq!(
        stdout,
        format!("Updated terminal script Build ({id}). {REFRESHED}\n")
    );
    assert_eq!(
        presets(&db).to_string(),
        json!([{
            "id": id, "name": "Build", "cwd": "apps/web", "commands": ["bun run build", "bun test"],
            "projectIds": null, "pinnedToBar": false, "executionMode": "new-tab",
            "cliImportPending": true, "cliTargetOrganizationId": ORG, "description": "d",
        }])
        .to_string()
    );

    let (_, stdout, _) = run(&["scripts", "delete", &id]);
    assert_eq!(
        stdout,
        format!("Deleted terminal script Build ({id}). {REFRESHED}\n")
    );
    let tombstone = json!([{
        "id": id, "name": "Build", "cwd": "apps/web", "commands": ["bun run build", "bun test"],
        "projectIds": null, "pinnedToBar": false, "executionMode": "new-tab", "description": "d",
        "cliDeletePending": true, "cliTargetOrganizationId": ORG,
    }]);
    assert_eq!(presets(&db).to_string(), tombstone.to_string());
    let (code, _, _) = run(&["scripts", "delete", &id]);
    assert_eq!((code, presets(&db).to_string()), (0, tombstone.to_string()));
    let (code, _, stderr) = run(&["scripts", "edit", &id, "--name", "x"]);
    assert_eq!(
        (code, stderr),
        (
            1,
            format!(
                "Error: Terminal script {id} is scheduled for deletion\nHint: Add it again with `organon scripts add`.\n"
            )
        )
    );
    let (_, stdout, _) = run(&["scripts", "list", "--json"]);
    assert_eq!(json_out(&stdout)[0]["status"], json!("deleting"));

    // --upsert edits the one live script with that name and refuses an ambiguous one.
    let (_, stdout, _) = run(&[
        "scripts",
        "add",
        "--name",
        "Dev",
        "--command",
        "a",
        "--description",
        "x",
        "--json",
    ]);
    let dev = json_out(&stdout)["id"].as_str().unwrap().to_owned();
    let (_, stdout, _) = run(&[
        "scripts",
        "add",
        "--name",
        "Dev",
        "--command",
        "b",
        "--upsert",
    ]);
    assert_eq!(
        stdout,
        format!("Updated terminal script Dev ({dev}). {REFRESHED}\n")
    );
    assert_eq!(
        presets(&db)[1].to_string(),
        json!({
            "id": dev, "name": "Dev", "cwd": "", "commands": ["b"], "projectIds": null,
            "pinnedToBar": true, "executionMode": "new-tab", "cliImportPending": true,
            "cliTargetOrganizationId": ORG,
        })
        .to_string()
    );
    let (_, stdout, _) = run(&[
        "scripts",
        "add",
        "--name",
        "Dev",
        "--command",
        "c",
        "--json",
    ]);
    let second = json_out(&stdout)["id"].as_str().unwrap().to_owned();
    let (code, _, stderr) = run(&[
        "scripts",
        "add",
        "--name",
        "Dev",
        "--command",
        "c",
        "--upsert",
    ]);
    assert_eq!(
        (code, stderr),
        (
            1,
            format!(
                "Error: 2 scripts are named Dev: {dev}, {second}\nHint: Delete the extras with `organon scripts delete <id>`, then retry.\n"
            )
        )
    );
    assert_eq!(hits.lock().unwrap().len(), 7);

    let refusals = [
        (
            vec![
                "scripts",
                "add",
                "--name",
                "a",
                "--command",
                "b",
                "--project",
                "nope",
            ],
            "Error: Invalid project UUID: nope\nHint: Pass the project UUID shown by `organon projects list`.\n",
        ),
        (
            vec!["scripts", "add", "--name", " ", "--command", "b"],
            "Error: Script name cannot be empty\nHint: Pass --name <name>.\n",
        ),
        (
            vec!["scripts", "add", "--name", "a", "--command", " "],
            "Error: Script commands cannot be empty\nHint: Pass one or more non-empty --command values.\n",
        ),
        (
            vec!["scripts", "edit", &dev],
            "Error: No fields to update\nHint: Pass --name, --command, --description, --cwd, --project, --all-projects, --execution-mode, --hidden, or --workspace-run\n",
        ),
        (
            vec![
                "scripts",
                "edit",
                &dev,
                "--project",
                PROJECT,
                "--all-projects",
            ],
            "Error: Cannot combine --project and --all-projects\nHint: Pass one or the other\n",
        ),
        (
            vec!["scripts", "delete", "missing"],
            "Error: Terminal script missing not found\nHint: Run `organon scripts list` to see script ids.\n",
        ),
    ];
    for (argv, expected) in refusals {
        let (code, _, stderr) = run(&argv);
        assert_eq!((code, stderr.as_str()), (1, expected), "{argv:?}");
    }
    let (code, _, stderr) = rig.run(
        &["scripts", "list"],
        &[
            ("ORGANON_ORGANIZATION_ID", " "),
            ("DESKTOP_NOTIFICATIONS_PORT", "9"),
        ],
    );
    assert_eq!(code, 0, "{stderr}");
    let (code, _, stderr) = rig.run(
        &["scripts", "delete", &dev],
        &[
            ("ORGANON_ORGANIZATION_ID", " "),
            ("DESKTOP_NOTIFICATIONS_PORT", "9"),
        ],
    );
    assert_eq!(
        (code, stderr.as_str()),
        (
            1,
            "Error: No active organization\nHint: Run: organon organization switch <id-or-slug>\n"
        )
    );
    let (_, stdout, _) = rig.run(
        &["scripts", "add", "--name", "z", "--command", "z"],
        &[("DESKTOP_NOTIFICATIONS_PORT", "9")],
    );
    assert!(
        stdout.ends_with(&format!("). {NOT_REFRESHED}\n")),
        "{stdout}"
    );
}

#[test]
fn scripts_refuse_a_column_drizzle_could_not_parse() {
    let rig = Rig::new(json!({}), &[]);
    let db = local_db(&rig.home().join(".organon"));
    let env = [("DESKTOP_NOTIFICATIONS_PORT", "9")];
    let refused = "Error: The terminal scripts in the Organon local database are not a JSON array\nHint: Nothing was written. Fix or clear the settings row's terminal_presets column in local.db.\n";
    db.execute(
        "INSERT INTO settings (id, terminal_presets) VALUES (1, 'null')",
        [],
    )
    .unwrap();
    assert_eq!(rig.run(&["scripts", "list", "--json"], &env).1, "[]\n");
    for column in ["{nope", r#"{"id":"a"}"#] {
        db.execute("UPDATE settings SET terminal_presets = ?1", [column])
            .unwrap();
        for argv in [
            &["scripts", "add", "--name", "a", "--command", "b"][..],
            &["scripts", "delete", "a"],
            &["scripts", "edit", "a", "--name", "b"],
            &["scripts", "list"],
        ] {
            let (code, _, stderr) = rig.run(argv, &env);
            assert_eq!((code, stderr.as_str()), (1, refused), "{column} {argv:?}");
        }
        let kept: String = db
            .query_row("SELECT terminal_presets FROM settings", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, column);
    }
}

#[test]
fn theme_set_keeps_the_rest_of_the_app_state() {
    let rig = Rig::new(json!({}), &[]);
    let app_home = rig.home().join(".organon");
    std::fs::create_dir_all(&app_home).unwrap();
    let state = app_home.join("app-state.json");
    std::fs::write(
        &state,
        r#"{"themeState":{"activeThemeId":"dark","extra":1},"other":true}"#,
    )
    .unwrap();
    let (port, hits) = notifications(200);
    let env = [("DESKTOP_NOTIFICATIONS_PORT", port.as_str())];

    let (code, stdout, _) = rig.run(&["settings", "theme", "set", "light"], &env);
    assert_eq!(
        (code, stdout.as_str()),
        (
            0,
            "Theme set to light. Applied to the running desktop app.\n"
        )
    );
    assert_eq!(
        std::fs::read_to_string(&state).unwrap(),
        serde_json::to_string_pretty(&json!({
            "themeState": {
                "activeThemeId": "light", "customThemes": [], "systemLightThemeId": "light",
                "systemDarkThemeId": "dark", "extra": 1,
            },
            "other": true,
        }))
        .unwrap()
    );
    assert_eq!(hits.lock().unwrap().len(), 1);
    let (code, stdout, _) = rig.run(&["settings", "theme", "get"], &env);
    assert_eq!((code, stdout.as_str()), (0, "light\n"));
    let (code, _, stderr) = rig.run(&["settings", "theme", "set", "nope"], &env);
    assert_eq!(code, 1);
    assert!(
        stderr.starts_with("Error: Unknown theme: nope\n"),
        "{stderr}"
    );
    let (code, _, stderr) = rig.run(&["settings", "theme", "set"], &env);
    assert_eq!(
        (code, stderr.as_str()),
        (
            1,
            "Error: Nothing to change\nHint: Pass a theme id, --system-light, or --system-dark. See: organon settings theme list\n"
        )
    );
}

#[test]
fn config_check_reports_a_broken_file_and_exits_1() {
    let rig = Rig::new(json!({}), &[]);
    let app_home = rig.home().join(".organon");
    std::fs::create_dir_all(&app_home).unwrap();
    std::fs::write(app_home.join("config.json"), "{ nope").unwrap();
    let (code, stdout, _) = rig.run(&["config", "check", "--json"], &[]);
    assert_eq!(code, 1, "{stdout}");
    let report = json_out(&stdout);
    assert_eq!(
        (report["exists"].clone(), report["valid"].clone()),
        (json!(true), json!(false))
    );
}
