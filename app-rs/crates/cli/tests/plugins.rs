//! `organon plugins`. Authoring replays the steps the TS CLI was recorded on
//! (fixtures/plugins_authoring.json) in a throwaway marketplace checkout and matches every output
//! and file byte for byte. The machine commands go to the desktop's local API (D-136): the rig
//! pins the procedure and input each one sends, and what it prints.

mod common;

use std::path::Path;
use std::process::Command;

use common::{Rig, wire};
use serde_json::{Value, json};

#[test]
fn authoring_matches_the_ts_cli_step_by_step() {
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugins_authoring.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let shown = root.display().to_string();
    let env = [
        ("PATH", "/usr/bin:/bin".to_owned()),
        ("HOME", home.display().to_string()),
        (
            "ORGANON_HOME_DIR",
            home.join(".organon").display().to_string(),
        ),
        ("TZ", "UTC".into()),
        ("LANG", "C".into()),
        ("NO_COLOR", "1".into()),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
    ];
    let command = |program: &str, cwd: &Path| {
        let mut command = Command::new(program);
        command
            .current_dir(cwd)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (*k, v)));
        command
    };
    for (i, step) in fixture["steps"].as_array().unwrap().iter().enumerate() {
        if let Some(file) = step["write"].as_str() {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, step["content"].as_str().unwrap()).unwrap();
        } else if let Some(args) = step["git"].as_array() {
            let cwd = root.join(step["cwd"].as_str().unwrap_or("market"));
            let args: Vec<&str> = args.iter().map(|a| a.as_str().unwrap()).collect();
            assert!(
                command("git", &cwd).args(&args).status().unwrap().success(),
                "step {i}"
            );
        } else if let Some(file) = step["read"].as_str() {
            let contents = std::fs::read_to_string(root.join(file)).unwrap();
            assert_eq!(
                contents.replace(&shown, "<root>"),
                step["expect"].as_str().unwrap(),
                "step {i}: {file}"
            );
        } else {
            let args: Vec<&str> = step["run"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            let cwd = root.join(step["cwd"].as_str().unwrap());
            let out = command(env!("CARGO_BIN_EXE_organon"), &cwd)
                .args(&args)
                .output()
                .unwrap();
            let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace(&shown, "<root>");
            assert_eq!(
                json!({
                    "code": out.status.code(),
                    "stdout": text(out.stdout),
                    "stderr": text(out.stderr),
                }),
                step["expect"],
                "step {i}: {args:?}"
            );
        }
    }
}

#[test]
fn a_version_that_is_not_a_string_is_not_semver() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("plugins/num")).unwrap();
    std::fs::write(
        root.join(".agent-marketplace.json"),
        r#"{"name":"m","plugins":[{"name":"num","source":"./plugins/num"}]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("plugins/num/plugin.json"),
        r#"{"name":"num","version":3}"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_organon"))
        .args(["plugins", "publish", "--bump", "patch"])
        .current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root)
        .output()
        .unwrap();
    assert_eq!(
        (out.status.code(), String::from_utf8(out.stderr).unwrap()),
        (Some(1), "Error: Version \"3\" is not semver.\n".to_owned())
    );
}

fn plugin_error(message: &str, plugin_error: Value) -> Value {
    json!({ "<error>": wire(json!({
        "message": message,
        "code": -32603,
        "data": { "code": "INTERNAL_SERVER_ERROR", "httpStatus": 500, "pluginError": plugin_error },
    })) })
}

fn plugin_calls(rig: &Rig) -> Vec<(String, Value)> {
    rig.api_calls()
        .into_iter()
        .filter(|(path, _)| path.starts_with("plugins."))
        .collect()
}

#[test]
fn the_machine_commands_ask_the_desktop() {
    let entries = json!([{
        "plugin": "docs", "marketplace": "m1", "skill": "review", "directory": "docs-review",
        "path": "/h/.agents/skills/docs-review", "description": "Review",
    }]);
    let rig = Rig::new(
        json!({
            "api:plugins.setEnabled": wire(json!({ "name": "docs", "marketplace": "m1", "enabled": false })),
            "api:plugins.uninstall": wire(json!({ "name": "docs", "marketplace": "m1", "version": "1.2.0" })),
            "api:plugins.sync": wire(json!({
                "plugins": 1, "skills": 1, "removed": 0, "mcpServers": 0, "mcpError": null, "entries": entries,
            })),
        }),
        &[],
    );
    let run = |argv: &[&str]| {
        let out = rig.run(argv, &[]);
        (out, plugin_calls(&rig))
    };

    let (out, calls) = run(&["plugins", "disable", "docs@m1"]);
    assert_eq!(out, (0, "docs disabled.\n".into(), String::new()));
    assert_eq!(
        calls,
        vec![(
            "plugins.setEnabled".into(),
            json!({ "name": "docs", "enabled": false, "marketplace": "m1" })
        )]
    );
    let (out, calls) = run(&["plugins", "enable", "docs", "--json"]);
    assert_eq!(out.0, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out.1).unwrap(),
        json!({ "name": "docs", "marketplace": "m1", "enabled": false })
    );
    assert_eq!(
        calls,
        vec![(
            "plugins.setEnabled".into(),
            json!({ "name": "docs", "enabled": true })
        )]
    );
    let (out, _) = run(&["plugins", "enable", "docs@m1", "--marketplace", "m2"]);
    assert_eq!(
        out,
        (
            1,
            String::new(),
            "Error: \"docs@m1\" names marketplace \"m1\" but --marketplace says \"m2\". Pass one or the other.\n".into()
        )
    );

    let (out, calls) = run(&["plugins", "remove", "docs", "--marketplace", "m1"]);
    assert_eq!(out, (0, "Removed docs@1.2.0 (m1).\n".into(), String::new()));
    assert_eq!(
        calls,
        vec![(
            "plugins.uninstall".into(),
            json!({ "name": "docs", "marketplace": "m1" })
        )]
    );

    let (out, calls) = run(&["plugins", "sync"]);
    assert_eq!(
        out,
        (
            0,
            "SKILL        PLUGIN  PATH                         \ndocs-review  docs    /h/.agents/skills/docs-review\n".into(),
            String::new()
        )
    );
    assert_eq!(calls, vec![("plugins.sync".into(), json!("<undefined>"))]);
    let (out, _) = run(&["plugins", "sync", "--json"]);
    assert_eq!(
        serde_json::from_str::<Value>(&out.1).unwrap(),
        json!([{ "directory": "docs-review", "plugin": "docs", "path": "/h/.agents/skills/docs-review" }])
    );
}

#[test]
fn a_plugin_error_gets_the_ts_hint_and_a_missing_desktop_is_named() {
    let rig = Rig::new(
        json!({
            "api:plugins.setEnabled": plugin_error(
                "\"docs\" is installed from m1, m2.",
                json!({ "code": "ambiguous", "plugin": "docs", "suggestion": "Both carry it." }),
            ),
            "api:plugins.uninstall": plugin_error(
                "\"gone\" is not installed.",
                json!({ "code": "not-installed", "plugin": "gone" }),
            ),
        }),
        &["api:plugins.sync"],
    );
    assert_eq!(
        rig.run(&["plugins", "enable", "docs"], &[]),
        (
            1,
            String::new(),
            "Error: \"docs\" is installed from m1, m2.\nHint: Both carry it. Name one with --marketplace <name>, or docs@<marketplace>.\n".into()
        )
    );
    assert_eq!(
        rig.run(&["plugins", "uninstall", "gone"], &[]).2,
        "Error: \"gone\" is not installed.\n"
    );
    assert_eq!(
        rig.run(&["plugins", "sync"], &[]).2,
        "Error: This Organon app cannot run `organon plugins sync` yet\nHint: Update Organon, then run it again\n"
    );
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    assert_eq!(
        rig.run(&["plugins", "sync"], &[("ORGANON_API_URL", &url)])
            .2,
        "Error: `organon plugins sync` needs the Organon desktop app running\nHint: Open Organon, then run it again\n"
    );
}
