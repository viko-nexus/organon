use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Deserialize;

use super::*;

/// The original run on scratch trees: `tests/fixtures/session_share.ts`.
const VECTORS: &str = include_str!("../../../../tests/fixtures/session_share.json");

#[derive(Deserialize)]
struct Case {
    name: String,
    agent: String,
    profile: String,
    main: String,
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
            std::fs::write(&path, text).unwrap();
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
                format!("file {mode:o} {}", std::fs::read_to_string(&path).unwrap())
            };
            out.insert(key, value);
        }
    }
    out
}

#[test]
fn shares_as_the_original_does() {
    let cases: Vec<Case> = serde_json::from_str(VECTORS).unwrap();
    assert!(cases.len() >= 12);
    for case in cases {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let root = root.to_str().unwrap();
        build(root, &case.before);
        assert_eq!(
            snapshot(root),
            case.before,
            "{}: the scratch tree",
            case.name
        );
        let spec = if case.agent == "claude" {
            &CLAUDE_SHARE
        } else {
            &CODEX_SHARE
        };
        let at = |relative: &str| format!("{root}/{relative}");
        share_session_state(&at(&case.profile), &at(&case.main), &at("home"), spec).unwrap();
        assert_eq!(snapshot(root), case.after, "{}", case.name);
    }
}

#[test]
fn relative_paths_touch_nothing() {
    for (profile, main, home) in [("p", "/m", "/h"), ("/p", "m", "/h"), ("/p", "/m", "h")] {
        assert_eq!(
            share_session_state(profile, main, home, &CODEX_SHARE),
            Err(Relative)
        );
    }
}

#[test]
fn a_name_that_is_not_utf8_is_found_before_anything_is_written() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let (home, main) = (root.join("home"), root.join("home/.codex"));
    let profile = home.join(".codex-two");
    std::fs::create_dir_all(profile.join("sessions/2026/12")).unwrap();
    std::fs::create_dir_all(&main).unwrap();
    let (home, main, p) = (
        home.to_str().unwrap(),
        main.to_str().unwrap(),
        profile.to_str().unwrap(),
    );
    assert!(names_readable(p, main, home, &CODEX_SHARE));
    let odd = std::ffi::OsStr::from_bytes(b"x\xff");
    if std::fs::write(profile.join(odd), "").is_err() {
        // APFS refuses such a name (EILSEQ); ext4 keeps it.
        return;
    }
    std::fs::remove_file(profile.join(odd)).unwrap();
    for parent in ["sessions/2026/12", "sessions.organon-merge"] {
        let at = profile.join(parent);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(odd), "").unwrap();
        assert!(!names_readable(p, main, home, &CODEX_SHARE), "{parent}");
        std::fs::remove_file(at.join(odd)).unwrap();
    }
    // What the share leaves alone is not read; its own scan skips such a name.
    std::fs::write(profile.join(odd), "").unwrap();
    std::fs::create_dir_all(profile.join("mine")).unwrap();
    std::fs::write(profile.join("mine").join(odd), "").unwrap();
    assert!(names_readable(p, main, home, &CODEX_SHARE));
    // Nor is a default home.
    assert!(names_readable(main, main, home, &CODEX_SHARE));
}

#[test]
fn a_cross_device_merge_leaves_the_tree_or_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let root = root.to_str().unwrap();
    let (profile, main) = (format!("{root}/p"), format!("{root}/m"));
    std::fs::create_dir_all(format!("{profile}/projects/a")).unwrap();
    std::fs::create_dir_all(format!("{profile}/todos.organon-merge/b")).unwrap();
    let other = |_: &str, _: &str| false;
    merge_and_link_session_dir(&profile, &main, "projects", other).unwrap();
    assert!(Path::new(&format!("{profile}/projects/a")).is_dir());
    merge_and_link_session_dir(&profile, &main, "todos", other).unwrap();
    assert!(Path::new(&format!("{profile}/todos/b")).is_dir());
    assert!(!Path::new(&format!("{profile}/todos.organon-merge")).exists());
}

#[test]
fn a_history_capture_scan_skips_a_name_that_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().to_str().unwrap();
    std::fs::write(dir.path().join("history.jsonl.organon-merge-2"), "").unwrap();
    let odd = std::ffi::OsStr::from_bytes(b"history.jsonl.organon-merge-\xff");
    if std::fs::write(dir.path().join(odd), "").is_err() {
        // APFS refuses such a name (EILSEQ); ext4 keeps it.
        return;
    }
    assert_eq!(
        history_pending_paths(profile, "history.jsonl").unwrap(),
        [format!("{profile}/history.jsonl.organon-merge-2")]
    );
}
