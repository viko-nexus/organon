//! The built `organon` binary against the TS CLI's own output.
//!
//! `golden/schema.json` is `organon schema` of the TS CLI (main 7b8993cb0a, 2.0.9). Step 30-2's
//! golden replaces the file as is. Until 30-11 the Rust CLI ports the commands one by one, so its
//! schema must equal the golden cut down to the commands it has, byte for byte.

use std::process::Command;

use serde_json::Value;

const GOLDEN_SCHEMA: &str = include_str!("golden/schema.json");

fn organon(args: &[&str]) -> (i32, String, String) {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_organon"))
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// The golden's commands whose path the Rust schema has too, recursively.
fn cut(golden: &[Value], ours: &[Value]) -> Vec<Value> {
    golden
        .iter()
        .filter_map(|command| {
            let mine = ours.iter().find(|c| c["path"] == command["path"])?;
            let mut command = command.clone();
            let children = cut(
                command["commands"].as_array().unwrap(),
                mine["commands"].as_array().unwrap(),
            );
            command["commands"] = Value::Array(children);
            Some(command)
        })
        .collect()
}

fn paths(commands: &[Value], out: &mut Vec<Value>) {
    for command in commands {
        out.push(command["path"].clone());
        paths(command["commands"].as_array().unwrap(), out);
    }
}

#[test]
fn the_golden_is_what_json_stringify_prints() {
    let golden: Value = serde_json::from_str(GOLDEN_SCHEMA).unwrap();
    assert_eq!(
        format!("{}\n", serde_json::to_string_pretty(&golden).unwrap()),
        GOLDEN_SCHEMA,
        "serde_json's pretty printer must print the golden as JSON.stringify(data, null, 2) did"
    );
}

#[test]
fn schema_matches_the_ts_cli_for_every_ported_command() {
    let (code, stdout, stderr) = organon(&["schema"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let ours: Value = serde_json::from_str(&stdout).unwrap();
    let mut golden: Value = serde_json::from_str(GOLDEN_SCHEMA).unwrap();

    let (mut ported, mut kept) = (Vec::new(), Vec::new());
    paths(ours["commands"].as_array().unwrap(), &mut ported);
    let commands = cut(
        golden["commands"].as_array().unwrap(),
        ours["commands"].as_array().unwrap(),
    );
    paths(&commands, &mut kept);
    assert_eq!(ported, kept, "every Rust command is in the TS CLI");
    golden["commands"] = Value::Array(commands);
    assert_eq!(
        stdout,
        format!("{}\n", serde_json::to_string_pretty(&golden).unwrap())
    );
}

#[test]
fn version_matches_the_ts_cli() {
    let golden: Value = serde_json::from_str(GOLDEN_SCHEMA).unwrap();
    let version = golden["version"].as_str().unwrap();
    assert_eq!(
        organon(&["--version"]),
        (0, format!("{version}\n"), String::new())
    );
    assert_eq!(organon(&["-v"]).1, format!("{version}\n"));
}

#[test]
fn quiet_prints_the_schema_on_one_line() {
    let (_, stdout, _) = organon(&["schema", "--quiet"]);
    let ours: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        stdout,
        format!("{}\n", serde_json::to_string(&ours).unwrap())
    );
}
