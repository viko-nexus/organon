use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Deserialize;

use super::*;

/// agent-setup's provisioning run on scratch trees: `tests/fixtures/provision.ts`.
const VECTORS: &str = include_str!("../../../../tests/fixtures/provision.json");

#[derive(Deserialize)]
struct Case {
    name: String,
    agent: String,
    profile: String,
    runs: Option<u32>,
    before: BTreeMap<String, String>,
    after: BTreeMap<String, String>,
}

fn build(root: &str, tree: &BTreeMap<String, String>) {
    for (key, value) in tree {
        let path = format!("{root}/{key}");
        std::fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
        if value == "dir" {
            std::fs::create_dir_all(&path).unwrap();
        } else if let Some(target) = value.strip_prefix("link ") {
            std::os::unix::fs::symlink(target.replace("$ROOT", root), &path).unwrap();
        } else {
            let (mode, text) = value["file ".len()..].split_once(' ').unwrap();
            std::fs::write(&path, text.replace("$ROOT", root)).unwrap();
            let mode = u32::from_str_radix(mode, 8).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    }
}

fn snapshot(root: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path().to_str().unwrap().to_owned();
            let key = path[root.len() + 1..].to_owned();
            let info = std::fs::symlink_metadata(&path).unwrap();
            let value = if info.file_type().is_symlink() {
                let target = std::fs::read_link(&path).unwrap();
                format!("link {}", target.to_str().unwrap().replace(root, "$ROOT"))
            } else if info.is_dir() {
                stack.push(path.clone());
                "dir".into()
            } else {
                let mode = info.permissions().mode() & 0o777;
                let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
                format!("file {mode:o} {}", text.replace(root, "$ROOT"))
            };
            out.insert(key, value);
        }
    }
    out
}

fn scratch() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let root = root.to_str().unwrap().to_owned();
    (dir, root)
}

fn places_in(root: &str, agent: Agent) -> (String, String, String) {
    let home = format!("{root}/home");
    let default_dir = match agent {
        Agent::Claude => format!("{home}/.claude"),
        Agent::Codex => format!("{home}/.codex"),
    };
    (home.clone(), format!("{home}/.organon"), default_dir)
}

#[test]
fn provisions_as_the_original_does() {
    let cases: Vec<Case> = serde_json::from_str(VECTORS).unwrap();
    assert!(cases.len() >= 7);
    for case in cases {
        let (_dir, root) = scratch();
        build(&root, &case.before);
        assert_eq!(
            snapshot(&root),
            case.before,
            "{}: the scratch tree",
            case.name
        );
        let agent = if case.agent == "claude" {
            Agent::Claude
        } else {
            Agent::Codex
        };
        let (home, app_home, default_dir) = places_in(&root, agent);
        let places = Places {
            home: &home,
            app_home: &app_home,
            default_dir: &default_dir,
        };
        let profile = format!("{root}/{}", case.profile);
        for _ in 0..case.runs.unwrap_or(1) {
            assert_eq!(check(agent, &profile, &places), Ok(()), "{}", case.name);
            provision(agent, &profile, &places).unwrap();
        }
        assert_eq!(snapshot(&root), case.after, "{}", case.name);
    }
}

#[test]
fn what_the_port_does_not_do_alike_is_refused_before_any_write() {
    let refused: [(&str, Agent, &str, &[u8]); 7] = [
        (
            "unparsed settings",
            Agent::Claude,
            "home/.claude-work/settings.json",
            b"{,}",
        ),
        (
            "a command that is a number",
            Agent::Claude,
            "home/.claude-work/settings.json",
            br#"{"hooks":{"Stop":[{"hooks":[{"command":5}]}]}}"#,
        ),
        (
            "a null inner hook",
            Agent::Codex,
            "home/.codex-work/hooks.json",
            br#"{"hooks":{"Stop":[{"hooks":[null]}]}}"#,
        ),
        (
            "an event named like a prototype member",
            Agent::Codex,
            "home/.codex-work/hooks.json",
            br#"{"hooks":{"toString":[]}}"#,
        ),
        (
            "text that is not UTF-8",
            Agent::Claude,
            "home/.claude/CLAUDE.md",
            b"\xff",
        ),
        (
            "a ledger surface that is not an object",
            Agent::Claude,
            "home/.claude-work/.organon-profile.json",
            br#"{"keys":{"settings.json":"x"}}"#,
        ),
        (
            "__proto__ in the shared settings",
            Agent::Claude,
            "home/.claude/settings.json",
            br#"{"__proto__":{"a":1}}"#,
        ),
    ];
    for (name, agent, file, bytes) in refused {
        let (_dir, root) = scratch();
        let path = format!("{root}/{file}");
        std::fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let (home, app_home, default_dir) = places_in(&root, agent);
        let places = Places {
            home: &home,
            app_home: &app_home,
            default_dir: &default_dir,
        };
        let profile = match agent {
            Agent::Claude => format!("{home}/.claude-work"),
            Agent::Codex => format!("{home}/.codex-work"),
        };
        let before = snapshot(&root);
        assert_eq!(check(agent, &profile, &places), Err(Differs), "{name}");
        assert_eq!(snapshot(&root), before, "{name}");
    }
}

#[test]
fn a_profile_with_its_own_skills_goes_to_the_original() {
    let (_dir, root) = scratch();
    let (home, app_home, default_dir) = places_in(&root, Agent::Claude);
    std::fs::create_dir_all(format!("{default_dir}/skills/a")).unwrap();
    std::fs::create_dir_all(format!("{home}/.claude-work/skills/mine")).unwrap();
    let places = Places {
        home: &home,
        app_home: &app_home,
        default_dir: &default_dir,
    };
    let profile = format!("{home}/.claude-work");
    assert_eq!(check(Agent::Claude, &profile, &places), Err(Differs));
    std::fs::remove_dir(format!("{home}/.claude-work/skills/mine")).unwrap();
    assert_eq!(check(Agent::Claude, &profile, &places), Ok(()));
}

#[test]
fn hook_commands_of_any_install_are_recognized() {
    let managed = Managed {
        notify_path: "/h/.organon/hooks/notify.sh".into(),
        guard_path: None,
    };
    for owned in [
        "/h/.organon/hooks/notify.sh",
        "\"$ORGANON_HOME_DIR/hooks/notify.sh\"",
        "/u/.organon-dev/hooks/notify.sh",
        "/w/organon-dev-data/hooks/notify.sh",
        "C:\\u\\.organon\\hooks\\notify.sh",
        "/u/.organon-a\u{85}b/hooks/notify.sh",
    ] {
        assert!(managed.owns(owned), "{owned}");
    }
    for mine in [
        "echo hi",
        "/u/organon/hooks/notify.sh",
        "/u/.organon-a b/hooks/notify.sh",
        "/u/.organon-a\u{feff}b/hooks/notify.sh",
        "/u/.organon/hooks/artifact-guard.sh",
    ] {
        assert!(!managed.owns(mine), "{mine}");
    }
}

#[test]
fn an_old_artifact_guard_of_organon_is_stripped_and_nobody_elses() {
    let managed = Managed {
        notify_path: "/h/.organon/hooks/notify.sh".into(),
        guard_path: Some("/h/.organon/hooks/artifact-guard.sh".into()),
    };
    for owned in [
        "/h/.organon/hooks/artifact-guard.sh",
        "\"$ORGANON_HOME_DIR/hooks/artifact-guard.sh\" || true",
        "/u/.organon-dev/hooks/artifact-guard.sh",
    ] {
        assert!(managed.owns(owned), "{owned}");
    }
    for theirs in [
        "/u/.paradev/hooks/artifact-guard.sh",
        "/u/hooks/artifact-guard.sh",
    ] {
        assert!(!managed.owns(theirs), "{theirs}");
    }
    let written = desired_hooks(Agent::Claude);
    assert!(!format!("{written:?}").contains("artifact-guard"));
}
