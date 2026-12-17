//! The git work of a turn's snapshots, as host-service does it (`workers/tasks/checkpoints.ts`):
//! commits under hidden refs, taken with an index of their own, so the user's staging area, HEAD
//! and branch stay as they are. Both hosts use the same refs, so each reads the other's turns.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use tokio::time::Instant;

const GIT_TIMEOUT: Duration = Duration::from_secs(15);
const PATH_BATCH: usize = 200;
const SHARED_TURN_TRAILER: &str = "Organon-Shared-Turn: true";
const REPO_LOCATION_VARS: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_PREFIX",
];
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Organon"),
    ("GIT_AUTHOR_EMAIL", "checkpoints@organon.localhost"),
    ("GIT_COMMITTER_NAME", "Organon"),
    ("GIT_COMMITTER_EMAIL", "checkpoints@organon.localhost"),
];

/// A turn, and what finds it again after the chat resumed under new IDs: the agent's own session
/// and the turn's tool calls.
pub(super) struct Turn {
    pub(super) session: String,
    pub(super) turn: String,
    pub(super) harness_session: Option<String>,
    pub(super) items: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Changes {
    root: String,
    before: String,
    after: String,
    files: Vec<ChangedFile>,
    /// Another chat in the same worktree ran a turn at the same time.
    pub(super) shared: bool,
    /// `after` is a snapshot of a turn still running.
    pub(super) live: bool,
    undone: bool,
    undo_skipped: Vec<String>,
    committed: Vec<String>,
    #[serde(skip)]
    pub(super) captured_at_ms: i64,
}

#[derive(Debug, Serialize)]
struct ChangedFile {
    path: String,
    status: &'static str,
    /// Null for a binary file.
    additions: Option<u64>,
    deletions: Option<u64>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub(super) enum Undo {
    Undone {
        restored: Vec<String>,
        /// Changed again since the turn, by anyone, so left as they are.
        skipped: Vec<String>,
    },
    Refused {
        reason: &'static str,
    },
}

impl Undo {
    pub(super) fn refused(reason: &'static str) -> Self {
        Self::Refused { reason }
    }
}

/// Git in one worktree, with the user's index or one of its own.
struct Git {
    root: PathBuf,
    index: Option<PathBuf>,
    until: Option<Instant>,
    _scratch: Option<Scratch>,
}

/// The folder of an index used once.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Git {
    fn at(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            index: None,
            until: None,
            _scratch: None,
        }
    }

    async fn run(&self, args: &[&str]) -> Result<String> {
        let mut command = crate::git_binary::command();
        for key in REPO_LOCATION_VARS {
            command.env_remove(key);
        }
        if let Some(index) = &self.index {
            command.env("GIT_INDEX_FILE", index).envs(IDENTITY);
        }
        let child = command
            .args(args)
            .current_dir(&self.root)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("could not start git")?;
        let pid = child.id();
        let limit = Instant::now() + GIT_TIMEOUT;
        let limit = self.until.map_or(limit, |until| until.min(limit));
        let output = child.wait_with_output();
        tokio::pin!(output);
        let Ok(output) = tokio::time::timeout_at(limit, &mut output).await else {
            // Asked to end, git removes its lock files; killed, it would leave them behind.
            if let Some(pid) = pid {
                let _ = tokio::process::Command::new("/bin/kill")
                    .arg(pid.to_string())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
            let _ = tokio::time::timeout(Duration::from_secs(2), output).await;
            bail!("git {} took too long", args[0]);
        };
        let output = output?;
        if !output.status.success() {
            bail!(
                "git {}: {}",
                args[0],
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Runs `args` on `values`, as many at a time as a command line holds. Nothing for none.
    async fn run_on(&self, args: &[&str], values: &[&str]) -> Result<String> {
        let mut output = String::new();
        for batch in values.chunks(PATH_BATCH) {
            output += &self.run(&[args, batch].concat()).await?;
        }
        Ok(output)
    }

    async fn commit_at(&self, name: &str) -> Option<String> {
        let name = format!("{name}^{{commit}}");
        let commit = self.run(&["rev-parse", "--verify", "--quiet", &name]).await;
        commit.ok().map(|sha| sha.trim().to_owned())
    }

    async fn update_ref(&self, name: &str, commit: &str) -> Result<()> {
        self.run(&["update-ref", name, commit]).await.map(|_| ())
    }

    async fn changed_names(&self, args: &[&str]) -> Result<Vec<String>> {
        let output = self
            .run(&[args, &["--name-only", "-z", "--no-renames"]].concat())
            .await?;
        Ok(fields(&output).map(str::to_owned).collect())
    }

    async fn message(&self, commit: &str) -> Result<String> {
        self.run(&["log", "-1", "--format=%B", commit]).await
    }
}

fn fields(output: &str) -> impl Iterator<Item = &str> {
    output.split('\0').filter(|field| !field.is_empty())
}

fn segment(id: &str) -> String {
    id.chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || "._-".contains(c) => c,
            _ => '_',
        })
        .collect()
}

fn turn_base(session: &str, turn: &str) -> String {
    format!(
        "refs/organon/chat-turns/{}/{}",
        segment(session),
        segment(turn)
    )
}

/// Where a settled turn is also kept, by what survives a resume.
fn anchor_base(harness_session: &str, item: &str) -> String {
    format!(
        "refs/organon/chat-turns/by-call/{}/{}",
        segment(harness_session),
        segment(item)
    )
}

struct Repo {
    root: PathBuf,
    index: PathBuf,
    /// The worktree's own index for snapshots, kept between them, so that git hashes a file again
    /// only when it changed.
    snapshot_index: PathBuf,
    /// The root as the chat's folder spells it, which git resolves through symlinks.
    shown_root: String,
}

/// `None` for a folder that is not in a repository.
async fn repo_at(cwd: &Path) -> Option<Repo> {
    let paths = Git::at(cwd)
        .run(&[
            "rev-parse",
            "--show-toplevel",
            "--git-path",
            "index",
            "--git-path",
            "organon-checkpoint-index",
        ])
        .await
        .ok()?;
    let mut paths = paths.trim().lines();
    let root = paths.next()?;
    let (index, snapshot_index) = (cwd.join(paths.next()?), cwd.join(paths.next()?));
    let same_folder = cwd
        .canonicalize()
        .is_ok_and(|real| real.to_string_lossy().to_lowercase() == root.to_lowercase());
    Some(Repo {
        root: root.into(),
        index,
        snapshot_index,
        shown_root: if same_folder {
            cwd.to_string_lossy().trim_end_matches('/').to_owned()
        } else {
            root.to_owned()
        },
    })
}

impl Repo {
    /// Copies the real index with its time: with a newer one, git would trust what it knows of a
    /// file edited in the same second as the index was written. A new repository has none to copy.
    fn seed(&self, to: &Path) -> std::io::Result<()> {
        if crate::git::copy_index(&self.index, to).is_err() {
            return Ok(());
        }
        let times = self.index.metadata()?;
        std::fs::File::options().write(true).open(to)?.set_times(
            std::fs::FileTimes::new()
                .set_accessed(times.accessed()?)
                .set_modified(times.modified()?),
        )
    }

    fn scratch(&self, until: Option<Instant>) -> Result<Git> {
        use std::os::unix::fs::DirBuilderExt;
        let id = crate::js::random_uuid().context("could not name a folder")?;
        let dir = std::env::temp_dir().join(format!("organon-checkpoint-{id}"));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let scratch = Scratch(dir);
        let index = scratch.0.join("index");
        self.seed(&index)?;
        Ok(Git {
            root: self.root.clone(),
            index: Some(index),
            until,
            _scratch: Some(scratch),
        })
    }

    /// Git with an index that holds the worktree as it is now, and its tree. The kept index gives
    /// way to a copy of the real one when it cannot be used, such as while the other host holds its
    /// lock, or once `git gc` dropped a blob that only this index names.
    async fn staged(&self, until: Option<Instant>) -> Result<(Git, String)> {
        async fn stage(git: Git) -> Result<(Git, String), (Git, anyhow::Error)> {
            let tree = async {
                git.run(&["add", "-A"]).await?;
                git.run(&["write-tree"]).await
            };
            match tree.await {
                Ok(tree) => Ok((git, tree.trim().to_owned())),
                Err(error) => Err((git, error)),
            }
        }
        if !self.snapshot_index.exists() {
            self.seed(&self.snapshot_index)?;
        }
        let kept = Git {
            root: self.root.clone(),
            index: Some(self.snapshot_index.clone()),
            until,
            _scratch: None,
        };
        let (kept, error) = match stage(kept).await {
            Ok(staged) => return Ok(staged),
            Err(failed) => failed,
        };
        if until.is_some_and(|until| Instant::now() >= until) {
            return Err(error);
        }
        // Reads the index and lists nothing. One git can no longer read is seeded afresh next time.
        if kept.run(&["ls-files", "--", ".git"]).await.is_err() {
            let _ = std::fs::remove_file(&self.snapshot_index);
        }
        stage(self.scratch(until)?)
            .await
            .map_err(|(_, error)| error)
    }

    /// The worktree as a commit whose parent is HEAD, so a later diff can tell a moved HEAD apart.
    async fn snapshot(&self, message: &str, until: Option<Instant>) -> Result<String> {
        let (git, tree) = self.staged(until).await?;
        let head = git.commit_at("HEAD").await;
        let mut args = vec!["commit-tree", &tree, "-m", message];
        if let Some(head) = &head {
            args.extend(["-p", head]);
        }
        Ok(git.run(&args).await?.trim().to_owned())
    }
}

/// Snapshots the worktree before a prompt. `false` outside a repository.
pub(super) async fn begin(cwd: &Path, session: &str, turn: &str, until: Instant) -> Result<bool> {
    let Some(repo) = repo_at(cwd).await else {
        return Ok(false);
    };
    let commit = repo
        .snapshot("organon chat turn before", Some(until))
        .await?;
    // The turn went on without it, and would never get the snapshot that ends it.
    ensure!(Instant::now() < until, "the snapshot came too late");
    let name = format!("{}/before", turn_base(session, turn));
    Git::at(&repo.root).update_ref(&name, &commit).await?;
    Ok(true)
}

/// Snapshots the worktree after a turn, also under its first tool call (`anchor`).
pub(super) async fn settle(
    cwd: &Path,
    session: &str,
    turn: &str,
    shared: bool,
    anchor: Option<(String, String)>,
) -> Result<()> {
    let repo = repo_at(cwd).await.context("no longer a repository")?;
    let mut message = "organon chat turn after".to_owned();
    if shared {
        message = format!("{message}\n\n{SHARED_TURN_TRAILER}");
    }
    let after = repo.snapshot(&message, None).await?;
    let git = Git::at(&repo.root);
    let base = turn_base(session, turn);
    git.update_ref(&format!("{base}/after"), &after).await?;
    let _ = git
        .run(&["update-ref", "-d", &format!("{base}/live")])
        .await;
    if let Some((harness_session, item)) = anchor
        && let Some(before) = git.commit_at(&format!("{base}/before")).await
    {
        let anchor = anchor_base(&harness_session, &item);
        git.update_ref(&format!("{anchor}/before"), &before).await?;
        git.update_ref(&format!("{anchor}/after"), &after).await?;
    }
    Ok(())
}

async fn diff_files(git: &Git, from: &str, to: &str) -> Result<Vec<ChangedFile>> {
    let diff = |format| {
        [
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "-z",
            format,
            from,
            to,
        ]
    };
    let (numstat, names) = (diff("--numstat"), diff("--name-status"));
    let (numstat, names) = tokio::try_join!(git.run(&numstat), git.run(&names))?;
    let mut names = fields(&names);
    let mut status = HashMap::new();
    while let (Some(code), Some(path)) = (names.next(), names.next()) {
        status.insert(path, code);
    }
    Ok(fields(&numstat)
        .filter_map(|record| {
            let mut parts = record.splitn(3, '\t');
            // `-` for a binary file.
            let mut lines = || parts.next().map(|count| count.parse().ok());
            let (additions, deletions) = (lines()?, lines()?);
            let path = parts.next()?;
            Some(ChangedFile {
                path: path.to_owned(),
                status: match status.get(path).and_then(|code| code.chars().next()) {
                    Some('A') => "added",
                    Some('D') => "deleted",
                    _ => "modified",
                },
                additions,
                deletions,
            })
        })
        .collect())
}

struct Heads {
    captured_at: i64,
    /// HEAD when each snapshot was taken; empty on an unborn branch.
    before: String,
    after: String,
}

async fn heads(git: &Git, before: &str, after: &str) -> Result<Heads> {
    let log = git
        .run(&[
            "log",
            "--no-walk=unsorted",
            "--format=%ct %P",
            before,
            after,
        ])
        .await?;
    let mut lines = log.lines().map(|line| {
        let (time, parent) = line.split_once(' ').unwrap_or((line, ""));
        (time, parent.to_owned())
    });
    let (time, before) = lines.next().context("a turn's snapshot is gone")?;
    let (_, after) = lines.next().context("a turn's snapshot is gone")?;
    Ok(Heads {
        captured_at: time.parse()?,
        before,
        after,
    })
}

/// When HEAD moved during the turn, the files the turn really touched: those that differed from
/// HEAD in either snapshot, and those in commits made while it ran. `None` when HEAD stayed put,
/// so every file counts.
async fn authored(
    git: &Git,
    before: &str,
    after: &str,
    heads: &Heads,
) -> Result<Option<HashSet<String>>> {
    if heads.before.is_empty() || heads.after.is_empty() || heads.before == heads.after {
        return Ok(None);
    }
    let (since, range) = (
        format!("--since=@{}", heads.captured_at),
        format!("{}..{}", heads.before, heads.after),
    );
    let (started, ended, commits) = (
        ["diff", &heads.before, before],
        ["diff", &heads.after, after],
        ["log", "--format=", &since, &range],
    );
    let (started, ended, commits) = tokio::try_join!(
        git.changed_names(&started),
        git.changed_names(&ended),
        git.changed_names(&commits),
    )?;
    Ok(Some(
        [started, ended, commits].concat().into_iter().collect(),
    ))
}

/// Files whose turn result HEAD holds now, with nothing left to commit.
async fn committed(
    git: &Git,
    after: &str,
    head_then: &str,
    files: &[ChangedFile],
) -> Result<Vec<String>> {
    let Some(head) = git.commit_at("HEAD").await.filter(|head| head != head_then) else {
        return Ok(Vec::new());
    };
    let (result, work) = (["diff", after, &head], ["diff", "HEAD"]);
    let (result, work) = tokio::try_join!(git.changed_names(&result), git.changed_names(&work))?;
    let open: HashSet<String> = [result, work].concat().into_iter().collect();
    Ok(files
        .iter()
        .map(|file| file.path.clone())
        .filter(|path| !open.contains(path))
        .collect())
}

impl Turn {
    /// Where its tool calls keep it, and the snapshot before it there.
    async fn anchors(&self, git: &Git) -> Result<Vec<(String, String)>> {
        let Some(harness_session) = self
            .harness_session
            .as_ref()
            .filter(|_| !self.items.is_empty())
        else {
            return Ok(Vec::new());
        };
        let names: Vec<String> = self
            .items
            .iter()
            .map(|item| format!("{}/before", anchor_base(harness_session, item)))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let refs = git
            .run_on(
                &["for-each-ref", "--format=%(refname) %(objectname)"],
                &names,
            )
            .await?;
        Ok(refs
            .lines()
            .filter_map(|line| line.split_once("/before "))
            .map(|(base, before)| (base.to_owned(), before.to_owned()))
            .collect())
    }

    /// The refs of a settled turn: its own, or those it left under its tool calls before a resume.
    async fn settled_base(&self, git: &Git) -> Result<Option<String>> {
        let own = turn_base(&self.session, &self.turn);
        if git.commit_at(&format!("{own}/before")).await.is_some() {
            return Ok(Some(own));
        }
        Ok(self
            .anchors(git)
            .await?
            .into_iter()
            .next()
            .map(|(base, _)| base))
    }
}

/// What a turn changed. `None` when it has no snapshots. A running turn (`live`) is compared with
/// the worktree now.
pub(super) async fn changes(cwd: &Path, turn: &Turn, live: bool) -> Result<Option<Changes>> {
    let Some(repo) = repo_at(cwd).await else {
        return Ok(None);
    };
    let git = Git::at(&repo.root);
    let base = if live {
        Some(turn_base(&turn.session, &turn.turn))
    } else {
        turn.settled_base(&git).await?
    };
    let Some(base) = base else { return Ok(None) };
    let Some(before) = git.commit_at(&format!("{base}/before")).await else {
        return Ok(None);
    };
    let settled = git.commit_at(&format!("{base}/after")).await;
    let running = live && settled.is_none();
    let after = match settled {
        Some(after) => after,
        None if live => {
            let message = format!("organon chat turn {} live", turn.turn);
            let after = repo.snapshot(&message, None).await?;
            git.update_ref(&format!("{base}/live"), &after).await?;
            after
        }
        None => return Ok(None),
    };
    let heads = heads(&git, &before, &after).await?;
    let (mut files, authored, message) = tokio::try_join!(
        diff_files(&git, &before, &after),
        authored(&git, &before, &after, &heads),
        git.message(&after),
    )?;
    if let Some(authored) = authored {
        files.retain(|file| authored.contains(&file.path));
    }
    let undone = git.commit_at(&format!("{base}/undone")).await;
    let undo_skipped = match &undone {
        Some(undone) => git.changed_names(&["diff", &before, undone]).await?,
        None => Vec::new(),
    };
    let committed = if running {
        Vec::new()
    } else {
        committed(&git, &after, &heads.after, &files).await?
    };
    Ok(Some(Changes {
        root: repo.shown_root,
        shared: message.contains(SHARED_TURN_TRAILER),
        live: running,
        undone: undone.is_some(),
        undo_skipped,
        committed,
        captured_at_ms: heads.captured_at * 1000,
        before,
        after,
        files,
    }))
}

#[derive(Debug, PartialEq)]
struct Entry {
    mode: String,
    oid: String,
}

impl Entry {
    fn is_file(&self) -> bool {
        matches!(self.mode.as_str(), "100644" | "100755")
    }
}

type Entries = HashMap<String, Entry>;

/// `<mode> <type> <oid>\t<path>` from ls-tree, `<mode> <oid> <stage>\t<path>` from ls-files.
fn entries(output: &str, oid: usize) -> Entries {
    fields(output)
        .filter_map(|record| {
            let (entry, path) = record.split_once('\t')?;
            let parts: Vec<&str> = entry.split(' ').collect();
            let entry = Entry {
                mode: (*parts.first()?).to_owned(),
                oid: (*parts.get(oid)?).to_owned(),
            };
            Some((path.to_owned(), entry))
        })
        .collect()
}

async fn tree_entries(git: &Git, commit: &str, paths: &[&str]) -> Result<Entries> {
    let args = ["ls-tree", "-r", "-z", "--full-tree", commit, "--"];
    Ok(entries(&git.run_on(&args, paths).await?, 2))
}

async fn index_entries(git: &Git, paths: &[&str]) -> Result<Entries> {
    let args = ["ls-files", "-s", "-z", "--"];
    Ok(entries(&git.run_on(&args, paths).await?, 1))
}

/// What the turn staged for files Undo puts back goes back to HEAD's version: an index entry
/// holding the turn's result, or a removal the turn staged. Anything else in the user's index stays.
async fn unstage(
    git: &Git,
    paths: &[&str],
    original: &Entries,
    result: &Entries,
    head: Option<&str>,
) -> Result<()> {
    let staged = index_entries(git, paths).await?;
    let in_head = match head {
        Some(head) => tree_entries(git, head, paths).await?,
        None => Entries::new(),
    };
    let oid = |entries: &Entries, path: &str| entries.get(path).map(|entry| entry.oid.clone());
    let by_turn: Vec<&str> = paths
        .iter()
        .copied()
        .filter(|path| match oid(result, path) {
            Some(left) => {
                oid(&staged, path).as_ref() == Some(&left) && oid(&in_head, path) != Some(left)
            }
            None => {
                !staged.contains_key(*path)
                    && original.contains_key(*path)
                    && in_head.contains_key(*path)
            }
        })
        .collect();
    let args = match head {
        Some(head) => vec!["reset", "-q", head, "--"],
        None => vec!["rm", "--cached", "-q", "--ignore-unmatch", "--"],
    };
    git.run_on(&args, &by_turn).await.map(|_| ())
}

#[derive(PartialEq)]
enum Kind {
    Nothing,
    File,
    Folder,
    Other,
}

fn kind_at(path: &Path) -> Kind {
    match path.symlink_metadata() {
        Err(_) => Kind::Nothing,
        Ok(found) if found.is_file() => Kind::File,
        Ok(found) if found.is_dir() => Kind::Folder,
        Ok(_) => Kind::Other,
    }
}

/// The folders above a path, inside the repository, from the nearest.
fn folders(path: &str) -> impl Iterator<Item = &Path> {
    Path::new(path)
        .ancestors()
        .skip(1)
        .filter(|folder| !folder.as_os_str().is_empty())
}

/// Whether every folder above `path` is a real folder or not there yet.
fn in_plain_folders(root: &Path, path: &str) -> bool {
    folders(path).all(|folder| matches!(kind_at(&root.join(folder)), Kind::Nothing | Kind::Folder))
}

/// Removes the folders a removed file leaves empty, but not one made before `since_ms`. Where the
/// file system records no creation time they go, as git would remove them.
fn remove_empty_folders(root: &Path, path: &str, since_ms: i64) {
    for folder in folders(path).map(|folder| root.join(folder)) {
        let made_since = folder.metadata().is_ok_and(|found| {
            found
                .created()
                .ok()
                .and_then(|made| made.duration_since(std::time::UNIX_EPOCH).ok())
                .is_none_or(|made| made.as_millis() as i64 >= since_ms)
        });
        if !made_since || std::fs::remove_dir(&folder).is_err() {
            return;
        }
    }
}

/// The snapshot before the turn with the files Undo skipped as the turn left them, so they can be
/// listed later.
async fn undone_commit(
    repo: &Repo,
    before: &str,
    skipped: &[String],
    result: &Entries,
) -> Result<String> {
    if skipped.is_empty() {
        return Ok(before.to_owned());
    }
    let git = repo.scratch(None)?;
    git.run(&["read-tree", &format!("{before}^{{tree}}")])
        .await?;
    let mut deleted = Vec::new();
    let mut kept = Vec::new();
    for path in skipped {
        match result.get(path) {
            Some(Entry { mode, oid }) => kept.push(format!("{mode},{oid},{path}")),
            None => deleted.push(path.as_str()),
        }
    }
    git.run_on(&["update-index", "--force-remove", "--"], &deleted)
        .await?;
    let kept: Vec<&str> = kept
        .iter()
        .flat_map(|entry| ["--cacheinfo", entry])
        .collect();
    git.run_on(&["update-index", "--add", "--replace"], &kept)
        .await?;
    let tree = git.run(&["write-tree"]).await?;
    let message = "organon chat turn undone";
    let commit = git
        .run(&["commit-tree", tree.trim(), "-p", before, "-m", message])
        .await?;
    Ok(commit.trim().to_owned())
}

/// Drops from `remove` what stands where a file that cannot be put back was: the turn made a folder
/// of a file, a file of a folder, or changed only the case of its name. Removed, it would leave
/// neither there.
fn keep_replacements(remove: &mut Vec<&str>, blocked: &[&str]) {
    let name = |path: &Path| path.to_string_lossy().to_lowercase();
    let files: HashSet<String> = blocked.iter().map(|path| name(Path::new(path))).collect();
    let above: HashSet<String> = blocked.iter().flat_map(|p| folders(p).map(name)).collect();
    remove.retain(|path| {
        let own = name(Path::new(path));
        !files.contains(&own)
            && !above.contains(&own)
            && !folders(path).any(|folder| files.contains(&name(folder)))
    });
}

/// Puts files back as they were before the turn, but only those that still hold exactly what the
/// turn left, at a path that is still a plain file in plain folders. Anything changed since, by
/// anyone, stays as it is and is listed. A turn that ran beside another chat is not undone: its
/// result holds that chat's edits too. HEAD, the branch and the user's own staged work stay.
pub(super) async fn undo(cwd: &Path, turn: &Turn, requested: &[String]) -> Result<Undo> {
    let missing = || Ok(Undo::refused("missing"));
    let Some(repo) = repo_at(cwd).await else {
        return missing();
    };
    let git = Git::at(&repo.root);
    let Some(base) = turn.settled_base(&git).await? else {
        return missing();
    };
    let (before, after) = (
        git.commit_at(&format!("{base}/before")).await,
        git.commit_at(&format!("{base}/after")).await,
    );
    let (Some(before), Some(after)) = (before, after) else {
        return missing();
    };
    let head = git.commit_at("HEAD").await;
    let heads = heads(&git, &before, &after).await?;
    if heads.before != heads.after || head.as_deref().unwrap_or_default() != heads.after {
        return Ok(Undo::refused("head-moved"));
    }
    if git.message(&after).await?.contains(SHARED_TURN_TRAILER) {
        return Ok(Undo::refused("shared"));
    }
    let requested: HashSet<&String> = requested.iter().collect();
    let changed: Vec<String> = diff_files(&git, &before, &after)
        .await?
        .into_iter()
        .map(|file| file.path)
        .filter(|path| requested.contains(path))
        .collect();
    let paths: Vec<&str> = changed.iter().map(String::as_str).collect();
    let (original, result) = tokio::try_join!(
        tree_entries(&git, &before, &paths),
        tree_entries(&git, &after, &paths),
    )?;
    let now = index_entries(&repo.staged(None).await?.0, &paths).await?;

    let (mut remove, mut recreate, mut blocked) = (Vec::new(), Vec::new(), Vec::new());
    for path in &paths {
        let (was, left) = (original.get(*path), result.get(*path));
        let unchanged_since = was.is_none_or(Entry::is_file)
            && left.is_none_or(Entry::is_file)
            && now.get(*path) == left;
        // Git skips an ignored file it no longer tracks, so a file back on disk where the turn
        // deleted one may be someone's, unseen above.
        let expected = if left.is_some() {
            Kind::File
        } else {
            Kind::Nothing
        };
        if unchanged_since
            && kind_at(&repo.root.join(path)) == expected
            && in_plain_folders(&repo.root, path)
        {
            if was.is_some() {
                recreate.push(*path);
            } else {
                remove.push(*path);
            }
        } else if was.is_some() {
            blocked.push(*path);
        }
    }
    keep_replacements(&mut remove, &blocked);
    let back = [remove.as_slice(), &recreate].concat();
    let restoring: HashSet<&str> = back.iter().copied().collect();
    let (restored, skipped): (Vec<String>, Vec<String>) = changed
        .iter()
        .cloned()
        .partition(|path| restoring.contains(path.as_str()));
    if restored.is_empty() {
        return Ok(Undo::Undone { restored, skipped });
    }
    // All that can fail without touching a file comes first.
    let undone = undone_commit(&repo, &before, &skipped, &result).await?;
    unstage(&git, &back, &original, &result, head.as_deref()).await?;
    for path in &remove {
        std::fs::remove_file(repo.root.join(path))
            .with_context(|| format!("could not remove {path}"))?;
        remove_empty_folders(&repo.root, path, heads.captured_at * 1000);
    }
    if !recreate.is_empty() {
        let scratch = repo.scratch(None)?;
        scratch
            .run(&["read-tree", &format!("{before}^{{tree}}")])
            .await?;
        scratch
            .run_on(&["checkout-index", "-f", "--"], &recreate)
            .await?;
    }
    let aliases = turn.anchors(&git).await?.into_iter();
    let aliases = aliases.filter(|(_, snapshot)| *snapshot == before);
    for base in std::iter::once(base).chain(aliases.map(|(base, _)| base)) {
        git.update_ref(&format!("{base}/undone"), &undone).await?;
    }
    Ok(Undo::Undone { restored, skipped })
}

#[cfg(test)]
mod tests;
