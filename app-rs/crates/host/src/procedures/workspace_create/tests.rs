//! Replays `vectors.json`: what the TypeScript originals return for the same inputs, written
//! by a throwaway bun script that imported them from `app/` on 2026-12-22.

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;

static VECTORS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("vectors.json")).expect("vectors.json parses")
});

fn cases(name: &str) -> &'static [Value] {
    VECTORS[name].as_array().expect(name)
}

fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|s| s.as_str().expect("string").to_owned())
        .collect()
}

#[test]
fn sanitize_branch_candidate_matches_the_original() {
    for case in cases("sanitizeBranchCandidate") {
        let input = case["input"].as_str().unwrap();
        assert_eq!(
            sanitize_branch_candidate(input),
            case["output"].as_str().unwrap(),
            "{input:?}"
        );
    }
}

#[test]
fn deduplicate_branch_name_matches_the_original() {
    for case in cases("deduplicateBranchName") {
        let candidate = case["candidate"].as_str().unwrap();
        let output = deduplicate_branch_name(candidate, &texts(&case["existing"]));
        assert_eq!(output, case["output"].as_str().unwrap(), "{candidate:?}");
    }
}

#[test]
fn deduplicate_branch_name_writes_a_split_pair_as_node_hands_it_on() {
    let split = format!("{}😀b", "a".repeat(93));
    let want = format!("{}\u{FFFD}-2", "a".repeat(93));
    assert_eq!(
        deduplicate_branch_name(&split, std::slice::from_ref(&split)),
        want
    );
    // The lone half is last, so the dash before it stays.
    let dashed = format!("{}-😀", "a".repeat(92));
    let want = format!("{}-\u{FFFD}-2", "a".repeat(92));
    assert_eq!(
        deduplicate_branch_name(&dashed, std::slice::from_ref(&dashed)),
        want
    );
}

#[test]
fn deduplicate_branch_name_falls_back_to_the_time_after_every_suffix() {
    let mut existing = vec!["x".to_owned()];
    existing.extend((2..10_000).map(|n| format!("x-{n}")));
    let name = deduplicate_branch_name("x", &existing);
    let suffix = name.strip_prefix("x-").expect("suffix");
    // `Date.now().toString(36)`: eight base-36 digits until the year 2059.
    assert_eq!(suffix.len(), 8, "{name}");
    assert!(i64::from_str_radix(suffix, 36).is_ok_and(|ms| ms > 1_766_000_000_000));
}

#[test]
fn prompt_branch_slug_matches_the_original() {
    for case in cases("promptBranchSlug") {
        let input = case["input"].as_str().unwrap();
        assert_eq!(
            prompt_branch_slug(input).as_deref(),
            text(&case["output"]),
            "{input:?}"
        );
    }
}

#[test]
fn derive_pr_local_branch_name_matches_the_original() {
    for case in cases("derivePrLocalBranchName") {
        let pr = &case["pr"];
        let got = derive_pr_local_branch_name(
            pr["number"].as_u64(),
            pr["headRefName"].as_str().unwrap(),
            pr["headRepositoryOwner"].as_str().unwrap(),
            pr["isCrossRepository"].as_bool().unwrap(),
        );
        let want = match text(&case["output"]) {
            Some(out) => Ok(out.to_owned()),
            None => Err(case["error"].as_str().unwrap()),
        };
        assert_eq!(got, want, "{pr}");
    }
}

fn setting(v: &Value) -> PrefixSetting<'_> {
    PrefixSetting {
        mode: v["branchPrefixMode"].as_str(),
        custom: v["branchPrefixCustom"].as_str(),
    }
}

#[test]
fn project_branch_prefix_matches_the_original() {
    for case in cases("resolveProjectBranchPrefix") {
        let host = case["host"].is_object().then(|| setting(&case["host"]));
        let source = prefix_source(setting(&case["project"]), host);
        // `getGitHubUsername`: the trimmed login, `null` when blank.
        let github = text(&case["github"])
            .map(js::trim)
            .filter(|g| !g.is_empty());
        let got = project_branch_prefix(
            source,
            text(&case["author"]),
            github,
            &texts(&case["existing"]),
        );
        assert_eq!(got.as_deref(), text(&case["output"]), "{case}");
    }
}

#[test]
fn project_worktrees_folder_matches_the_original() {
    for case in cases("resolveProjectWorktreesFolder") {
        let project = &case["project"];
        let got = project_worktrees_folder(
            project["id"].as_str().unwrap(),
            project["name"].as_str().unwrap(),
            &texts(&case["others"]),
        );
        assert_eq!(got, case["output"].as_str().unwrap(), "{case}");
    }
}

#[test]
fn get_project_worktrees_folder_reads_the_other_projects() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "create table projects (id text primary key, name text not null default '');
         insert into projects (id, name) values ('p1', 'app'), ('p2', 'web');",
    )
    .unwrap();
    // Its own row is not another project.
    assert_eq!(
        get_project_worktrees_folder(&conn, "p1", "app").unwrap(),
        "app"
    );
    assert_eq!(
        get_project_worktrees_folder(&conn, "p3-long-id", "App").unwrap(),
        "App-p3-long-"
    );
}

#[test]
fn safe_resolve_worktree_path_matches_the_original() {
    // The script ran with `ORGANON_HOME_DIR=/Users/me/.organon`.
    for case in cases("safeResolveWorktreePath") {
        let got = safe_resolve_worktree_path(
            case["folder"].as_str().unwrap(),
            case["branch"].as_str().unwrap(),
            text(&case["base"]),
            "/Users/me/.organon",
        );
        let want = match text(&case["output"]) {
            Some(out) => Ok(out.to_owned()),
            None => Err(case["error"].as_str().unwrap().to_owned()),
        };
        assert_eq!(got, Some(want), "{case}");
    }
    // A relative base is the original's: it resolves against its own working folder.
    assert_eq!(
        safe_resolve_worktree_path("f", "b", Some("rel"), "/h"),
        None
    );
}

#[test]
fn initial_command_matches_the_original() {
    for case in cases("resolveInitialCommand") {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let root = root.to_str().unwrap();
        for sub in ["repo", "worktree", "home"] {
            std::fs::create_dir_all(format!("{root}/{sub}")).unwrap();
        }
        for (path, content) in case["files"].as_object().unwrap() {
            let path = format!("{root}/{path}");
            std::fs::create_dir_all(node_path::dirname(&path)).unwrap();
            std::fs::write(&path, content.as_str().unwrap()).unwrap();
        }
        let worktree = format!("{root}/worktree");
        let worktree = case["worktree"].as_bool().unwrap().then_some(&*worktree);
        let got = super::super::config::initial_command(
            &format!("{root}/repo"),
            worktree,
            "proj-1",
            &format!("{root}/home"),
        );
        let name = case["name"].as_str().unwrap();
        let output = &case["output"];
        let want = if output.is_null() {
            Ok(None)
        } else if output["initialCommand"]
            .as_str()
            .unwrap()
            .starts_with("printf ")
        {
            // An invalid config: the original prints zod's or the TOML parser's messages.
            Err(())
        } else {
            let command = output["initialCommand"].as_str().unwrap();
            let cwd = text(&output["cwd"]).map(str::to_owned);
            Ok(Some((command.replace("<root>", root), cwd)))
        };
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn friendly_branch_names_use_the_same_words() {
    let words = &VECTORS["friendlyWords"];
    let (predicates, objects) = &*FRIENDLY_WORDS;
    let sha = |list: &[&str]| -> String {
        let digest = Sha256::digest(list.join("\n").as_bytes());
        digest.iter().map(|b| format!("{b:02x}")).collect()
    };
    assert_eq!(
        predicates.len() as u64,
        words["predicates"].as_u64().unwrap()
    );
    assert_eq!(objects.len() as u64, words["objects"].as_u64().unwrap());
    assert_eq!(sha(predicates), words["predicatesSha256"].as_str().unwrap());
    assert_eq!(sha(objects), words["objectsSha256"].as_str().unwrap());
    let shape = Regex::new("^[a-z]+-[a-z]+$").unwrap();
    for _ in 0..50 {
        let name = generate_friendly_branch_name();
        let (predicate, object) = name.split_once('-').unwrap();
        assert!(shape.is_match(&name), "{name}");
        assert!(
            predicates.contains(&predicate) && objects.contains(&object),
            "{name}"
        );
    }
    for sample in texts(&words["samples"]) {
        assert!(shape.is_match(&sample), "{sample}");
    }
}
