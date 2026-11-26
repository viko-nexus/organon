//! `project.detectExternalWorktrees` (projects/external-worktrees): git worktrees other agent
//! tools left in the home folder that no workspace tracks, grouped by repository (wave 3a,
//! third part).

use serde_json::{Value, json};

use super::git::git;
use super::{Answer, Ctx, read_db};
use crate::js;
use crate::node_path;
use crate::trpc::Output;

/// One source: its id, the folders whose repositories are the tool's own clones, and its roots
/// with their scan depth, all relative to the home folder.
type Source = (
    &'static str,
    &'static [&'static str],
    &'static [(&'static str, usize)],
);

/// Repositories found, in the original's map order, with their worktrees and sources.
type Candidates = Vec<(String, Vec<(String, &'static str)>)>;

/// `EXTERNAL_WORKTREE_SOURCES` (sources.ts).
const SOURCES: &[Source] = &[
    (
        "conductor",
        &[
            "conductor/cloud-workspaces",
            "conductor/remote-workspace-sync",
        ],
        &[("conductor/workspaces", 2)],
    ),
    ("t3code", &[], &[(".t3/worktrees", 2)]),
    ("orca", &[], &[("orca/workspaces", 2)]),
    ("emdash", &[], &[("emdash/worktrees", 2)]),
    ("claude-squad", &[], &[(".claude-squad/worktrees", 1)]),
    ("cursor", &[], &[(".cursor/worktrees", 2)]),
    ("herdr", &[], &[(".herdr/worktrees", 2)]),
    ("paseo", &[], &[(".paseo/worktrees", 2)]),
];

const MAX_ENTRIES_PER_ROOT: usize = 5000;

/// The original runs the scan in a worker with this limit; past it, its answer is its own.
const SCAN_LIMIT: std::time::Duration = std::time::Duration::from_millis(4_000);

/// `normalizeWorktreePath`: the real path, else `path.resolve`.
fn normalize(path: &str) -> Option<String> {
    match std::fs::canonicalize(path) {
        Ok(real) => real.to_str().map(str::to_owned),
        Err(_) => node_path::resolve(&[path]),
    }
}

fn is_directory(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

fn with_trailing_sep(path: &str) -> String {
    if path.ends_with('/') {
        path.to_owned()
    } else {
        format!("{path}/")
    }
}

/// `readdirSync` as Node returns it: libuv sorts the names byte-wise. `None` for a name that
/// is not UTF-8.
fn read_sorted(dir: &str) -> Option<Option<Vec<(String, std::fs::FileType)>>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Some(None);
    };
    let mut out = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().into_string().ok()?;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        out.push((name, kind));
    }
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Some(Some(out))
}

/// `findWorktreeDirs`: folders with a `.git` file, up to `max_depth` below `root`.
fn find_worktree_dirs(root: &str, max_depth: usize) -> Option<Vec<String>> {
    fn walk(
        dir: &str,
        depth: usize,
        max_depth: usize,
        visited: &mut usize,
        found: &mut Vec<String>,
    ) -> Option<()> {
        if *visited >= MAX_ENTRIES_PER_ROOT {
            return Some(());
        }
        let Some(entries) = read_sorted(dir)? else {
            return Some(());
        };
        *visited += entries.len();
        if entries.iter().any(|(n, k)| n == ".git" && k.is_file()) {
            found.push(dir.to_owned());
            return Some(());
        }
        if depth >= max_depth {
            return Some(());
        }
        for (name, kind) in &entries {
            if !kind.is_dir() || name == "node_modules" || name == ".git" {
                continue;
            }
            walk(
                &node_path::join(&[dir, name]),
                depth + 1,
                max_depth,
                visited,
                found,
            )?;
        }
        Some(())
    }
    let mut found = Vec::new();
    let mut visited = 0;
    if is_directory(root) {
        walk(root, 0, max_depth, &mut visited, &mut found)?;
    }
    Some(found)
}

/// A small file's text. `Some(None)` when it cannot be read; `None` when it is not UTF-8,
/// which Node would read with U+FFFD in it.
fn read_text(file: &str) -> Option<Option<String>> {
    match std::fs::read(file) {
        Ok(bytes) => String::from_utf8(bytes).ok().map(Some),
        Err(_) => Some(None),
    }
}

/// `readPointer`: the text after `prefix` in a small file, trimmed.
fn read_pointer(file: &str, prefix: &str) -> Option<Option<String>> {
    let Some(content) = read_text(file)? else {
        return Some(None);
    };
    Some(
        js::trim(&content)
            .strip_prefix(prefix)
            .map(|rest| js::trim(rest).to_owned()),
    )
}

/// `resolveMainRepo`: the repository a linked worktree belongs to. `None` for text or a path
/// that is not UTF-8.
fn resolve_main_repo(worktree: &str) -> Option<Option<String>> {
    let Some(git_dir) = read_pointer(&node_path::join(&[worktree, ".git"]), "gitdir:")? else {
        return Some(None);
    };
    if git_dir.is_empty() {
        return Some(None);
    }
    let absolute = if node_path::is_absolute(&git_dir) {
        git_dir
    } else {
        node_path::resolve(&[worktree, &git_dir])?
    };
    let Some(common) = read_text(&node_path::join(&[&absolute, "commondir"]))? else {
        return Some(None);
    };
    let common_dir = node_path::resolve(&[&absolute, js::trim(&common)])?;
    if js::basename(&common_dir) != ".git" {
        return Some(None);
    }
    let repo = node_path::dirname(&common_dir);
    if !is_directory(&repo) {
        return Some(None);
    }
    normalize(&repo).map(Some)
}

struct Found {
    path: String,
    branch: String,
    source: &'static str,
}

/// The scan, before git is asked about each repository: (repo, [(worktree, source)]) in the
/// order the original's maps keep. `None` for anything it cannot read the same way.
fn candidates(home: &str) -> Option<Candidates> {
    let mut tool_owned = Vec::new();
    for (_, owned, _) in SOURCES {
        for dir in *owned {
            tool_owned.push(with_trailing_sep(&normalize(&node_path::join(&[
                home, dir,
            ]))?));
        }
    }
    let mut by_repo: Candidates = Vec::new();
    for (source, _, roots) in SOURCES {
        for (root, depth) in *roots {
            let root = normalize(&node_path::join(&[home, root]))?;
            for worktree in find_worktree_dirs(&root, *depth)? {
                let Some(repo) = resolve_main_repo(&worktree)? else {
                    continue;
                };
                let prefix = with_trailing_sep(&repo);
                if tool_owned
                    .iter()
                    .any(|owned| prefix.starts_with(owned.as_str()))
                {
                    continue;
                }
                let path = normalize(&worktree)?;
                let at = match by_repo.iter().position(|(r, _)| *r == repo) {
                    Some(at) => at,
                    None => {
                        by_repo.push((repo, Vec::new()));
                        by_repo.len() - 1
                    }
                };
                let list = &mut by_repo[at].1;
                match list.iter_mut().find(|(p, _)| *p == path) {
                    Some(entry) => entry.1 = source,
                    None => list.push((path, source)),
                }
            }
        }
    }
    Some(by_repo)
}

pub async fn detect(ctx: Ctx) -> Answer {
    let Some(home) = ctx.home.clone() else {
        return Answer::Original;
    };
    let tracked = read_db(&ctx, |conn| {
        conn.prepare(
            "select \"workspaces\".\"worktree_path\" from \"workspaces\" left join \"projects\" on \"projects\".\"id\" = \"workspaces\".\"project_id\" where (\"workspaces\".\"archived_at\" is null or \"projects\".\"deleted_at\" is not null)",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()
    })
    .await;
    let Some(tracked) = tracked else {
        return Answer::Original;
    };
    let scan = async move {
        let tracked = tokio::task::spawn_blocking(move || {
            tracked
                .iter()
                .map(|p| normalize(p))
                .collect::<Option<Vec<_>>>()
        })
        .await
        .ok()??;
        let home_for_scan = home.clone();
        let by_repo = tokio::task::spawn_blocking(move || candidates(&home_for_scan))
            .await
            .ok()??;
        let mut repos: Vec<(String, Vec<Found>)> = Vec::new();
        for (repo, candidates) in by_repo {
            let Ok(raw) = git(&repo, &["worktree", "list", "--porcelain"]).await else {
                continue;
            };
            let mut worktrees = Vec::new();
            for record in super::workspace_creation::parse_worktrees(&raw) {
                if record.bare || record.prunable {
                    continue;
                }
                let Some(branch) = record.branch.filter(|b| !b.is_empty()) else {
                    continue;
                };
                let path = normalize(&record.path)?;
                let Some((_, source)) = candidates.iter().find(|(p, _)| *p == path) else {
                    continue;
                };
                if tracked.contains(&path) {
                    continue;
                }
                worktrees.push(Found {
                    path,
                    branch,
                    source,
                });
            }
            if worktrees.is_empty() {
                continue;
            }
            worktrees.sort_by(|a, b| js::locale_compare(&a.path, &b.path));
            repos.push((repo, worktrees));
        }
        repos.sort_by(|a, b| js::locale_compare(&js::basename(&a.0), &js::basename(&b.0)));
        Some(repos)
    };
    let Ok(Some(repos)) = tokio::time::timeout(SCAN_LIMIT, scan).await else {
        return Answer::Original;
    };
    let out: Vec<Value> = repos
        .into_iter()
        .map(|(repo, worktrees)| {
            json!({
                "repoPath": repo,
                "name": js::basename(&repo),
                "worktrees": worktrees
                    .into_iter()
                    .map(|w| json!({ "path": w.path, "branch": w.branch, "source": w.source }))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    Answer::Value(Output::json(json!({ "repos": out })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_worktree_points_at_its_repository() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let repo = base.join("repo");
        let git_dir = repo.join(".git/worktrees/wt");
        std::fs::create_dir_all(&git_dir)?;
        std::fs::write(git_dir.join("commondir"), "../..\n")?;
        let wt = base.join("wt");
        std::fs::create_dir_all(&wt)?;
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", git_dir.display()))?;
        let wt_path = wt.to_str().unwrap_or_default();
        assert_eq!(
            resolve_main_repo(wt_path),
            Some(repo.to_str().map(str::to_owned))
        );
        std::fs::write(wt.join(".git"), "not a pointer")?;
        assert_eq!(resolve_main_repo(wt_path), Some(None));
        // Node reads these bytes as U+FFFD; the scan is then the original's to answer.
        std::fs::write(wt.join(".git"), b"gitdir: /x\xff\n")?;
        assert_eq!(resolve_main_repo(wt_path), None);
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", git_dir.display()))?;
        std::fs::write(git_dir.join("commondir"), b"../..\xff")?;
        assert_eq!(resolve_main_repo(wt_path), None);
        assert!(std::path::Path::new(&base).exists());
        Ok(())
    }
}
