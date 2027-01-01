//! The built `organon` binary against the TS CLI's own output: the golden files of step 30-2 in
//! `app/packages/cli/test/golden` (see its README). Until 30-11 the Rust CLI ports the commands
//! one by one, so its schema must equal the golden cut down to the commands it has, and every
//! ported command's help must equal its golden, byte for byte.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../app/packages/cli/test/golden")
}

fn golden(name: &str) -> String {
    std::fs::read_to_string(golden_dir().join(name)).unwrap()
}

fn results() -> Value {
    serde_json::from_str(&golden("results.json")).unwrap()
}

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
    let golden: Value = serde_json::from_str(&golden("schema.json")).unwrap();
    assert_eq!(
        format!("{}\n", serde_json::to_string_pretty(&golden).unwrap()),
        self::golden("schema.json"),
        "serde_json's pretty printer must print the golden as JSON.stringify(data, null, 2) did"
    );
}

#[test]
fn schema_matches_the_ts_cli_for_every_ported_command() {
    let (code, stdout, stderr) = organon(&["schema"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let ours: Value = serde_json::from_str(&stdout).unwrap();
    let mut golden: Value = serde_json::from_str(&golden("schema.json")).unwrap();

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
    let version = golden("commands/version.txt");
    assert_eq!(organon(&["--version"]), (0, version.clone(), String::new()));
    assert_eq!(organon(&["-v"]).1, version);
}

/// The golden's cases run on the Rust binary: exit code, stdout and stderr.
fn check_case(file: &str) {
    let case = &results()[file];
    let argv: Vec<&str> = case["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let (code, stdout, stderr) = organon(&argv);
    assert_eq!(
        (code, stdout.as_str(), stderr.as_str()),
        (
            case["exitCode"].as_i64().unwrap() as i32,
            golden(file).as_str(),
            case["stderr"].as_str().unwrap()
        ),
        "{file}"
    );
}

/// Groups whose help lists commands not ported yet, so it cannot match its golden until they are.
const GROUPS_PORTED_IN_PART: &[&str] = &[
    "agents",
    "panes",
    "projects",
    "sessions",
    "terminals",
    "workspaces",
];

#[test]
fn help_of_every_ported_command_matches_the_ts_cli() {
    let (_, stdout, _) = organon(&["schema"]);
    let ours: Value = serde_json::from_str(&stdout).unwrap();
    let mut ported = Vec::new();
    paths(ours["commands"].as_array().unwrap(), &mut ported);
    assert!(!ported.is_empty());
    let mut golden_paths = Vec::new();
    let schema: Value = serde_json::from_str(&golden("schema.json")).unwrap();
    paths(schema["commands"].as_array().unwrap(), &mut golden_paths);
    let mut in_part = Vec::new();
    for path in ported {
        let children = |list: &[Value]| {
            list.iter()
                .filter(|p| p.as_array().unwrap().starts_with(path.as_array().unwrap()))
                .count()
        };
        if children(&golden_paths) != children(&paths_of(&ours)) {
            in_part.push(path[0].as_str().unwrap().to_owned());
            continue;
        }
        let path: Vec<&str> = path
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect();
        check_case(&format!("help/{}.txt", path.join(".")));
        // `-h`, and the flag anywhere on the line, give the same screen.
        let mut late = path.clone();
        late.insert(0, "-h");
        assert_eq!(
            organon(&late).1,
            golden(&format!("help/{}.txt", path.join(".")))
        );
    }
    assert_eq!(in_part, GROUPS_PORTED_IN_PART);
}

fn paths_of(schema: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    paths(schema["commands"].as_array().unwrap(), &mut out);
    out
}

#[test]
fn parse_errors_of_ported_commands_match_the_ts_cli() {
    for file in [
        "commands/error.unknown-option.txt",
        "commands/error.missing-option.txt",
        "commands/error.missing-option.json",
    ] {
        check_case(file);
    }
}

#[test]
fn unknown_command_is_refused_as_the_ts_cli_refuses_it() {
    check_case("commands/error.unknown-command.txt");
}

#[test]
fn suggestion_list_is_the_ts_cli_top_level() {
    let schema: Value = serde_json::from_str(&golden("schema.json")).unwrap();
    let top = schema["commands"].as_array().unwrap();
    // The runner's tree: the groups (meta.ts) first, then the commands, each sorted.
    let (groups, commands): (Vec<&Value>, Vec<&Value>) = top
        .iter()
        .partition(|c| !c["commands"].as_array().unwrap().is_empty());
    let nodes: Vec<&Value> = groups.into_iter().chain(commands).collect();
    let mut names: Vec<&str> = nodes
        .iter()
        .map(|c| c["path"][0].as_str().unwrap())
        .collect();
    for node in &nodes {
        names.extend(
            node["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| a.as_str().unwrap()),
        );
    }
    assert_eq!(names, organon_cli::commands::TS_ROOT_NAMES);
}

#[test]
fn bare_organon_prints_the_root_help() {
    let (code, bare, stderr) = organon(&[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(bare.starts_with(&format!("organon v{}\n", organon_cli::VERSION)));
    assert_eq!(organon(&["--help"]).1, bare);
    assert_eq!(organon(&["--json"]).1, bare);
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
