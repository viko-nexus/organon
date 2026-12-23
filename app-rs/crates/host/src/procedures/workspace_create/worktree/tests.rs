//! Replays `git_vectors.json`: what host-service's helpers did on scratch repositories built by
//! the same steps (a bare remote, a seed and a clone in a temporary folder, fixed commit dates),
//! recorded by a throwaway bun script on 2026-12-22. Only temporary repositories, no network.

use std::sync::LazyLock;

use serde_json::{Value, json};

use super::*;
use crate::procedures::git_write::tests::test_env;

static VECTORS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../git_vectors.json")).expect("git_vectors.json parses")
});

fn env() -> Env {
    let mut env = test_env();
    env.insert("GIT_CONFIG_NOSYSTEM".into(), "1".into());
    env
}

/// The script's `run`: git with fixed names and dates, files, hooks, removals.
fn run_steps(root: &str, steps: &[Value]) {
    for step in steps {
        let at = |key: &str| step[key].as_str().map(|p| format!("{root}/{p}"));
        if let Some(path) = at("write") {
            std::fs::create_dir_all(node_path::dirname(&path)).unwrap();
            std::fs::write(&path, step["content"].as_str().unwrap_or("")).unwrap();
            continue;
        }
        if let Some(path) = at("rm") {
            std::fs::remove_dir_all(&path).unwrap();
            continue;
        }
        if let Some(path) = at("hook") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(node_path::dirname(&path)).unwrap();
            let body = step["body"].as_str().unwrap();
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            continue;
        }
        let date = format!(
            "{} +0000",
            1_700_000_000 + step["date"].as_i64().unwrap_or(0)
        );
        let args: Vec<String> = step["git"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().replace("<root>", root))
            .collect();
        let cwd = format!("{root}/{}", step["cwd"].as_str().unwrap_or("."));
        let out = std::process::Command::new("git")
            .args(&args)
            .current_dir(cwd)
            .env_clear()
            .envs(env())
            .envs([
                ("GIT_AUTHOR_DATE", date.as_str()),
                ("GIT_COMMITTER_DATE", &date),
                ("GIT_AUTHOR_NAME", "T"),
                ("GIT_AUTHOR_EMAIL", "t@t"),
                ("GIT_COMMITTER_NAME", "T"),
                ("GIT_COMMITTER_EMAIL", "t@t"),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// A temporary folder built from the base steps and `extra`, by its real path.
fn fresh(extra: &[Value]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let root = root.to_str().unwrap().to_owned();
    let mut steps = VECTORS["base"].as_array().unwrap().clone();
    steps.extend(extra.iter().cloned());
    run_steps(&root, &steps);
    (dir, root)
}

fn git_out(root: &str, cwd: &str, args: &[&str]) -> Option<String> {
    let cwd = format!("{root}/{cwd}");
    if !Path::new(&cwd).exists() {
        return None;
    }
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env())
        .output()
        .unwrap();
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|s| !s.is_empty())
}

/// The script's `tree`: every file (with its text) and link (with its target), `.git` left out.
fn tree(dir: &str, prefix: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let mut list = Vec::new();
    for name in names {
        if name == ".git" && prefix.is_empty() {
            continue;
        }
        let path = format!("{dir}/{name}");
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let rel = format!("{prefix}{name}");
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&path).unwrap();
            list.push(format!("{rel} -> {}", target.display()));
        } else if meta.is_dir() {
            list.extend(tree(&path, &format!("{rel}/")));
        } else {
            list.push(format!(
                "{rel}: {}",
                std::fs::read_to_string(&path).unwrap()
            ));
        }
    }
    list
}

fn sub(root: &str, value: Value) -> Value {
    serde_json::from_str(&value.to_string().replace(root, "<root>")).unwrap()
}

fn upstream_json(found: Option<(String, String)>) -> Value {
    found.map_or(
        Value::Null,
        |(r, b)| json!({ "remote": r, "remoteBranch": b }),
    )
}

#[tokio::test]
async fn refs_resolve_as_the_original_does() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let env = env();
    for case in VECTORS["refs"].as_array().unwrap() {
        let input = case["input"].as_str();
        let got = match case["fn"].as_str().unwrap() {
            "resolveRef" => resolve_ref(&env, &repo, input.unwrap())
                .await
                .unwrap()
                .map_or(Value::Null, |r| r.json()),
            "resolveDefaultBranchName" => json!(default_branch_name(&env, &repo).await),
            "resolveUpstream" => upstream_json(resolve_upstream(&env, &repo, input.unwrap()).await),
            "resolveStartPoint" => resolve_start_point(&env, &repo, input).await.json(),
            "listBranchNames" => json!(list_branch_names(&env, &repo).await),
            other => panic!("{other}"),
        };
        assert_eq!(got, case["output"], "{case}");
    }
}

#[tokio::test]
async fn a_new_branch_start_point_fetches_its_base() {
    let env = env();
    for case in VECTORS["newStart"].as_array().unwrap() {
        let (_dir, root) = fresh(&[]);
        let repo = format!("{root}/repo");
        let got = resolve_new_branch_start_point(&env, &repo, case["input"].as_str()).await;
        assert_eq!(got.json(), case["output"], "{case}");
        let origin_main = git_out(&root, "repo", &["rev-parse", "origin/main"]);
        assert_eq!(
            origin_main.as_deref(),
            case["originMainAfter"].as_str(),
            "{case}"
        );
        let remote_main = git_out(&root, "remote", &["rev-parse", "main"]);
        assert_eq!(
            remote_main.as_deref(),
            case["remoteMain"].as_str(),
            "{case}"
        );
    }
}

fn plan_of(v: &Value) -> Plan {
    let start = &v["startPoint"];
    let name = || start["shortName"].as_str().unwrap().to_owned();
    let start_point = match start["kind"].as_str().unwrap() {
        "local" => Ref::Local { short_name: name() },
        "remote-tracking" => Ref::RemoteTracking {
            short_name: name(),
            remote: start["remote"].as_str().unwrap().to_owned(),
        },
        "tag" => Ref::Tag { short_name: name() },
        _ => Ref::Head,
    };
    assert_eq!(start_point.json(), *start);
    Plan {
        branch: v["branch"].as_str().unwrap().to_owned(),
        start_point,
        used_existing_branch: v["usedExistingBranch"].as_bool().unwrap(),
    }
}

fn pairs(list: Vec<(String, String)>) -> Value {
    json!(
        list.into_iter()
            .map(|(b, p)| json!([b, p]))
            .collect::<Vec<_>>()
    )
}

#[tokio::test]
async fn worktrees_are_added_as_the_original_adds_them() {
    let env = env();
    for case in VECTORS["adds"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let (_dir, root) = fresh(case["extra"].as_array().unwrap());
        let repo = format!("{root}/repo");
        let plan = plan_of(&VECTORS["plans"][case["plan"].as_str().unwrap()]);
        let sparse: Vec<String> = serde_json::from_value(case["sparse"].clone()).unwrap();
        let added = add_branch_worktree(&env, &repo, &plan, &format!("{root}/wt"), &sparse).await;
        match (&added, case["error"].as_str()) {
            (Ok(created), None) => assert_eq!(created.path(), format!("{root}/wt"), "{name}"),
            // The original's git refuses the folder; this hands it back before git runs.
            (Err(AddFailure::HandBack), Some(e)) if e.contains("already exists") => {}
            (Err(AddFailure::Git(text)), Some(e)) => {
                assert_eq!(text.replace(&root, "<root>"), e, "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
        let got = json!({
            "worktrees": sub(&root, pairs(worktree_branches(&env, &repo).await)),
            "files": sub(&root, json!(tree(&format!("{root}/wt"), ""))),
            "head": git_out(&root, "wt", &["rev-parse", "HEAD"]),
            "upstream": git_out(&root, "repo", &["config", "--get", &format!("branch.{}.merge", plan.branch)]),
        });
        for key in ["worktrees", "files", "head", "upstream"] {
            assert_eq!(got[key], case[key], "{name}: {key}");
        }
        let in_use = is_branch_in_use_by_worktree_error(case["error"].as_str().unwrap_or(""));
        assert_eq!(
            in_use,
            name == "branch checked out in the main checkout",
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_worktree_map_skips_detached_and_prunable_entries() {
    let steps = [
        json!({ "git": ["worktree", "add", "-q", "-b", "kept", "<root>/w1"], "cwd": "repo" }),
        json!({ "git": ["worktree", "add", "-q", "--detach", "<root>/w2"], "cwd": "repo" }),
        json!({ "git": ["worktree", "add", "-q", "-b", "gone", "<root>/w3"], "cwd": "repo" }),
        json!({ "rm": "w3" }),
    ];
    let (_dir, root) = fresh(&steps);
    let repo = format!("{root}/repo");
    let got = sub(&root, pairs(worktree_branches(&env(), &repo).await));
    assert_eq!(got, VECTORS["worktreeList"]);
    assert_eq!(
        worktree_of_branch(&env(), &repo, "kept").await,
        Some(format!("{root}/w1"))
    );
    // Pruning frees the branch whose folder is gone.
    prune_worktrees(&env(), &repo).await;
    let listed = git_out(&root, "repo", &["worktree", "list", "--porcelain"]).unwrap();
    assert!(!listed.contains("/w3"), "{listed}");
}

#[tokio::test]
async fn claude_context_is_shared_as_the_original_shares_it() {
    let env = env();
    for case in VECTORS["shares"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let in_worktree = |s: &&Value| s["write"].as_str().is_some_and(|w| w.starts_with("wt/"));
        let extra = case["extra"].as_array().unwrap();
        let mut steps: Vec<Value> = extra.iter().filter(|s| !in_worktree(s)).cloned().collect();
        steps.push(
            json!({ "git": ["worktree", "add", "-q", "-b", "share", "<root>/wt"], "cwd": "repo" }),
        );
        steps.extend(extra.iter().filter(in_worktree).cloned());
        let (_dir, root) = fresh(&steps);
        let (repo, wt) = (format!("{root}/repo"), format!("{root}/wt"));
        let result =
            |s: Shared| json!({ "copied": s.copied, "linkedAgentMemory": s.linked_agent_memory });
        let first = share_claude_context(&env, &repo, &wt).await.unwrap();
        let second = share_claude_context(&env, &repo, &wt).await.unwrap();
        assert_eq!(result(first), case["first"], "{name}");
        assert_eq!(result(second), case["second"], "{name}");
        assert_eq!(sub(&root, json!(tree(&wt, ""))), case["worktree"], "{name}");
        let memory = tree(&format!("{repo}/.claude/agent-memory-local"), "");
        assert_eq!(json!(memory), case["memory"], "{name}");
        let exclude = std::fs::read_to_string(format!("{repo}/.git/info/exclude")).unwrap();
        assert_eq!(json!(exclude), case["exclude"], "{name}");
    }
    let same = share_claude_context(&env, "/x/repo", "/x/repo/")
        .await
        .unwrap();
    assert_eq!(same, Shared::default());
    assert!(share_claude_context(&env, "rel", "/x").await.is_err());
}

#[tokio::test]
async fn planning_checks_out_existing_branches_and_refuses_tags() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let env = env();
    let plan = plan_branch_source(&env, &repo, "local-only", None)
        .await
        .unwrap();
    assert_eq!(plan.branch, "Local-Only");
    assert!(plan.used_existing_branch);
    assert_eq!(
        plan_branch_source(&env, &repo, "v1.0", None).await,
        Err(PlanError::BadRequest(
            "\"v1.0\" is a tag, not a branch — cannot check out into a workspace".into()
        ))
    );
    assert_eq!(
        plan_branch_source(&env, &repo, "-D", Some("main")).await,
        Err(PlanError::BadRequest(
            "\"-D\" is not a valid branch name".into()
        ))
    );
    let plan = plan_branch_source(&env, &repo, "fresh", Some("main"))
        .await
        .unwrap();
    assert_eq!(plan.branch, "fresh");
    assert!(!plan.used_existing_branch);
    assert_eq!(plan.start_point, Ref::remote_tracking("origin", "main"));
    let not_a_repo = plan_branch_source(&env, &root, "x", None).await;
    assert!(
        matches!(not_a_repo, Err(PlanError::Git(_))),
        "{not_a_repo:?}"
    );
}

#[tokio::test]
async fn a_rollback_only_ever_removes_the_worktree_it_added() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let env = env();
    let plan = |branch: &str| Plan {
        branch: branch.into(),
        start_point: Ref::Head,
        used_existing_branch: false,
    };
    // A folder with the user's file, an empty folder and a link: each is handed back as it is.
    std::fs::create_dir_all(format!("{root}/taken")).unwrap();
    std::fs::write(format!("{root}/taken/mine.txt"), "keep").unwrap();
    std::fs::create_dir_all(format!("{root}/empty")).unwrap();
    std::os::unix::fs::symlink(format!("{root}/taken"), format!("{root}/link")).unwrap();
    for (folder, branch) in [("taken", "b1"), ("empty", "b2"), ("link", "b3")] {
        let path = format!("{root}/{folder}");
        let added = add_branch_worktree(&env, &repo, &plan(branch), &path, &[]).await;
        assert!(matches!(added, Err(AddFailure::HandBack)), "{folder}");
        assert!(std::fs::symlink_metadata(&path).is_ok(), "{folder}");
        assert_eq!(worktree_of_branch(&env, &repo, branch).await, None);
    }
    assert_eq!(
        std::fs::read_to_string(format!("{root}/taken/mine.txt")).unwrap(),
        "keep"
    );
    assert!(
        std::fs::symlink_metadata(format!("{root}/link"))
            .unwrap()
            .is_symlink()
    );
    // The one it added goes; its neighbour and the main checkout stay.
    let path = format!("{root}/nested/ours");
    let created = add_branch_worktree(&env, &repo, &plan("ours"), &path, &[])
        .await
        .unwrap();
    assert!(Path::new(&format!("{path}/a.txt")).exists());
    created.roll_back(&env, &repo).await.unwrap();
    assert!(!Path::new(&path).exists());
    assert_eq!(worktree_of_branch(&env, &repo, "ours").await, None);
    assert_eq!(
        worktree_of_branch(&env, &repo, "main").await,
        Some(repo.clone())
    );
    assert_eq!(
        std::fs::read_to_string(format!("{root}/taken/mine.txt")).unwrap(),
        "keep"
    );
}

#[tokio::test]
async fn a_rollback_refuses_a_folder_that_is_no_longer_the_one_it_added() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let env = env();
    let add = |branch: &'static str| {
        let (env, repo, path) = (env.clone(), repo.clone(), format!("{root}/wt/{branch}"));
        async move {
            let plan = Plan {
                branch: branch.into(),
                start_point: Ref::Head,
                used_existing_branch: false,
            };
            let created = add_branch_worktree(&env, &repo, &plan, &path, &[])
                .await
                .unwrap();
            (created, path)
        }
    };
    // Moved away, a link to it left at the path.
    let (created, path) = add("linked").await;
    let moved = format!("{root}/moved");
    std::fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert!(created.roll_back(&env, &repo).await.is_err());
    assert!(Path::new(&format!("{moved}/a.txt")).exists());
    assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());

    // git no longer lists it.
    let (created, path) = add("unlisted").await;
    std::fs::remove_dir_all(format!("{repo}/.git/worktrees/unlisted")).unwrap();
    assert!(created.roll_back(&env, &repo).await.is_err());
    assert!(Path::new(&format!("{path}/a.txt")).exists());

    // Removed and made again at the same path.
    let (created, path) = add("again").await;
    std::fs::rename(&path, format!("{root}/again-old")).unwrap();
    std::fs::create_dir(&path).unwrap();
    std::fs::write(format!("{path}/mine.txt"), "keep").unwrap();
    assert!(created.roll_back(&env, &repo).await.is_err());
    assert!(Path::new(&format!("{path}/mine.txt")).exists());
    assert!(Path::new(&format!("{root}/again-old/a.txt")).exists());
}

#[tokio::test]
async fn a_start_point_that_reads_as_an_option_is_handed_back() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let plan = Plan {
        branch: "b".into(),
        start_point: Ref::Local {
            short_name: "--orphan".into(),
        },
        used_existing_branch: false,
    };
    let path = format!("{root}/wt/b");
    let added = add_branch_worktree(&env(), &repo, &plan, &path, &[]).await;
    assert!(matches!(added, Err(AddFailure::HandBack)));
    assert!(!Path::new(&path).exists());
}

#[tokio::test]
async fn a_failed_sparse_checkout_takes_its_worktree_back_down() {
    // A failing hook is tolerated once the branch is checked out at the path, so this one
    // moves HEAD to another branch first: the checkout then counts as failed. It writes to
    // stderr, as simple-git counts a non-zero exit with nothing there as a success.
    let (_dir, root) = fresh(&[json!({
        "hook": "repo/.git/hooks/post-checkout",
        "body": "git symbolic-ref HEAD refs/heads/elsewhere; echo moved >&2; exit 1"
    })]);
    let repo = format!("{root}/repo");
    let env = env();
    let plan = Plan {
        branch: "sparse-fail".into(),
        start_point: Ref::Head,
        used_existing_branch: false,
    };
    let path = format!("{root}/wt");
    let added = add_branch_worktree(&env, &repo, &plan, &path, &["docs".into()]).await;
    assert!(matches!(added, Err(AddFailure::Git(_))), "{added:?}");
    assert!(!Path::new(&path).exists());
}

#[tokio::test]
async fn the_create_records_its_config() {
    let (_dir, root) = fresh(&[]);
    let repo = format!("{root}/repo");
    let env = env();
    let plan = Plan {
        branch: "cfg".into(),
        start_point: Ref::Head,
        used_existing_branch: false,
    };
    let path = format!("{root}/wt");
    let _kept = add_branch_worktree(&env, &repo, &plan, &path, &[])
        .await
        .unwrap();
    enable_push_auto_setup_remote(&env, &repo, &path).await;
    record_base_branch(&env, &repo, "cfg", "main").await;
    let get = |key: &str| git_out(&root, "wt", &["config", "--get", key]);
    assert_eq!(get("push.autoSetupRemote").as_deref(), Some("true"));
    assert_eq!(get("branch.cfg.base").as_deref(), Some("main"));
    // A failure is only logged.
    record_base_branch(&env, &format!("{root}/missing"), "cfg", "main").await;
}
