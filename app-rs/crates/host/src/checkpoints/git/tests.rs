//! host-service's own checks of its snapshots (`gitCheckpoints.test.ts`), for this host's.

use super::*;
use serde_json::{Value, json};

struct Worktree {
    dir: tempfile::TempDir,
}

const ALL: [&str; 3] = ["gone.txt", "new.txt", "tracked.txt"];

impl Worktree {
    fn new() -> Self {
        let work = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        work.git(&["init", "-q", "-b", "main"]);
        work.git(&["config", "user.email", "test@example.com"]);
        work.git(&["config", "user.name", "test"]);
        work.git(&["config", "commit.gpgsign", "false"]);
        work.write("tracked.txt", "one\ntwo\n");
        work.write("gone.txt", "old\n");
        work.commit("init");
        work
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn git_with(&self, env: &[(&str, &str)], args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(self.dir.path())
            .envs(env.iter().copied())
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_with(&[], args)
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.path(path)).ok()
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.path(path)).unwrap();
    }

    async fn begin(&self) {
        let until = Instant::now() + GIT_TIMEOUT;
        assert!(
            begin(self.dir.path(), "rust:s1", "t1", until)
                .await
                .unwrap()
        );
    }

    async fn settle(&self) {
        settle(self.dir.path(), "rust:s1", "t1", false, None)
            .await
            .unwrap();
    }

    /// A turn that edited, added and deleted a file.
    async fn edited_turn(&self) {
        self.begin().await;
        self.write("tracked.txt", "agent\n");
        self.write("new.txt", "agent\n");
        self.remove("gone.txt");
        self.settle().await;
    }

    async fn changes(&self, live: bool) -> Value {
        json!(changes(self.dir.path(), &t1(), live).await.unwrap())
    }

    async fn try_undo(&self, paths: &[&str]) -> Result<Undo> {
        let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
        undo(self.dir.path(), &t1(), &paths).await
    }

    async fn undo(&self, paths: &[&str]) -> Value {
        json!(self.try_undo(paths).await.unwrap())
    }
}

fn t1() -> Turn {
    Turn {
        session: "rust:s1".into(),
        turn: "t1".into(),
        harness_session: None,
        items: Vec::new(),
    }
}

#[tokio::test]
async fn counts_every_file_a_turn_changed_and_leaves_the_index_alone() {
    let work = Worktree::new();
    work.write("staged.txt", "staged by the user\n");
    work.git(&["add", "staged.txt"]);
    let state = || {
        (
            work.git(&["rev-parse", "HEAD"]),
            work.git(&["diff", "--cached", "--name-only"]),
        )
    };
    let at_start = state();

    work.begin().await;
    work.write("tracked.txt", "one\n2\nthree\n");
    work.write("made-by-shell.txt", "a\nb\n");
    work.write("image.bin", "\0\x01");
    work.remove("gone.txt");
    let live = work.changes(true).await;
    work.settle().await;
    let settled = work.changes(false).await;
    let late = work.changes(true).await;

    let files = json!([
        {"path":"gone.txt","status":"deleted","additions":0,"deletions":1},
        {"path":"image.bin","status":"added","additions":null,"deletions":null},
        {"path":"made-by-shell.txt","status":"added","additions":2,"deletions":0},
        {"path":"tracked.txt","status":"modified","additions":2,"deletions":1}
    ]);
    assert_eq!(live["files"], files);
    assert_eq!(live["live"], true);
    assert_eq!(settled["files"], files);
    assert_eq!(
        settled,
        json!({
            "root": work.dir.path(), "before": settled["before"], "after": settled["after"],
            "files": files, "shared": false, "live": false, "undone": false,
            "undoSkipped": [], "committed": []
        })
    );
    assert_eq!(late, settled, "a live read of a turn that ended");
    let refs = work.git(&["for-each-ref", "--format=%(refname)", "refs/organon"]);
    assert_eq!(
        refs,
        "refs/organon/chat-turns/rust_s1/t1/after\nrefs/organon/chat-turns/rust_s1/t1/before\n"
    );
    assert_eq!(state(), at_start);
    assert!(work.path(".git/organon-checkpoint-index").exists());
}

#[tokio::test]
async fn leaves_out_files_that_changed_only_because_head_moved() {
    let work = Worktree::new();
    work.git(&["checkout", "-q", "-b", "upstream"]);
    work.write("pulled.txt", "from upstream\n");
    work.git(&["add", "pulled.txt"]);
    let long_ago = "2020-01-01T00:00:00Z";
    work.git_with(
        &[
            ("GIT_AUTHOR_DATE", long_ago),
            ("GIT_COMMITTER_DATE", long_ago),
        ],
        &["commit", "-q", "-m", "upstream work"],
    );
    work.git(&["checkout", "-q", "main"]);

    work.begin().await;
    work.write("mine.txt", "agent\n");
    work.git(&["merge", "-q", "--ff-only", "upstream"]);
    work.settle().await;

    let files = work.changes(false).await["files"].clone();
    assert_eq!(files.as_array().unwrap().len(), 1, "{files}");
    assert_eq!(files[0]["path"], "mine.txt");
    assert_eq!(
        work.undo(&["mine.txt"]).await,
        json!({"status":"refused","reason":"head-moved"})
    );
}

#[tokio::test]
async fn undoes_a_turn_but_for_files_changed_since() {
    let work = Worktree::new();
    work.edited_turn().await;
    work.write("new.txt", "edited by the user\n");

    assert_eq!(
        work.undo(&ALL).await,
        json!({"status":"undone","restored":["gone.txt","tracked.txt"],"skipped":["new.txt"]})
    );
    assert_eq!(work.read("tracked.txt").unwrap(), "one\ntwo\n");
    assert_eq!(work.read("gone.txt").unwrap(), "old\n");
    assert_eq!(work.read("new.txt").unwrap(), "edited by the user\n");
    assert_eq!(work.git(&["diff", "--cached", "--name-only"]), "");
    let later = work.changes(false).await;
    assert_eq!(later["undone"], true);
    assert_eq!(later["undoSkipped"], json!(["new.txt"]));
}

#[tokio::test]
async fn undoes_only_the_files_asked_for() {
    let work = Worktree::new();
    work.edited_turn().await;
    work.write("new.txt", "edited by the user\n");

    work.undo(&["gone.txt", "new.txt", "never-touched.txt"])
        .await;

    assert_eq!(work.read("tracked.txt").unwrap(), "agent\n");
    let later = work.changes(false).await;
    assert_eq!(later["undoSkipped"], json!(["new.txt"]));
}

#[tokio::test]
async fn leaves_alone_a_swapped_file_or_folder_and_a_name_git_could_misread() {
    let work = Worktree::new();
    work.write("dir/x.txt", "x\n");
    work.write("config", "file\n");
    work.commit("shapes");
    work.begin().await;
    work.remove("config");
    work.write("config/a.json", "{}\n");
    std::fs::remove_dir_all(work.path("dir")).unwrap();
    work.write("dir", "now a file\n");
    work.write(":weird", "agent\n");
    work.settle().await;
    work.write("config/user.json", "mine\n");
    work.write("dir", "edited by the user\n");
    work.write(":weird", "edited by the user\n");

    assert_eq!(
        work.undo(&[":weird", "config", "config/a.json", "dir", "dir/x.txt"])
            .await,
        json!({"status":"undone","restored":[],
            "skipped":[":weird","config","config/a.json","dir","dir/x.txt"]})
    );
    assert_eq!(work.read("config/user.json").unwrap(), "mine\n");
    assert_eq!(work.read("dir").unwrap(), "edited by the user\n");
    assert_eq!(work.read(":weird").unwrap(), "edited by the user\n");
    assert_eq!(work.read("config/a.json").unwrap(), "{}\n");
}

/// Removing only the replacement would leave neither it nor the user's file.
#[tokio::test]
async fn keeps_a_replacement_when_what_it_replaced_cannot_come_back() {
    let work = Worktree::new();
    work.write("config", "the user's\n");
    work.write("dir/x.txt", "the user's\n");
    work.write("Name.txt", "the user's\n");
    work.begin().await;
    work.remove("config");
    work.write("config/deep/a.json", "agent\n");
    std::fs::remove_dir_all(work.path("dir")).unwrap();
    work.write("dir", "agent\n");
    work.remove("Name.txt");
    // A card read meanwhile makes the new name another file to git.
    work.changes(true).await;
    work.write("name.txt", "agent\n");
    work.write("other.txt", "agent\n");
    work.settle().await;
    let swapped = [
        "Name.txt",
        "config",
        "config/deep/a.json",
        "dir",
        "dir/x.txt",
        "name.txt",
    ];

    let undone = work.undo(&[&swapped[..], &["other.txt"]].concat()).await;

    assert_eq!(work.read("config/deep/a.json").unwrap(), "agent\n");
    assert_eq!(work.read("dir").unwrap(), "agent\n");
    assert_eq!(work.read("other.txt"), None);
    if work.path("NAME.TXT").exists() {
        assert_eq!(work.read("name.txt").unwrap(), "agent\n");
        assert_eq!(
            undone,
            json!({"status":"undone","restored":["other.txt"],"skipped":swapped})
        );
    } else {
        assert_eq!(work.read("Name.txt").unwrap(), "the user's\n");
    }
}

/// The folder the turn made in place of a file is gone again, so the file can come back, while
/// the turn's file in it is one the user removed.
#[tokio::test]
async fn puts_a_file_back_where_the_user_removed_its_replacement() {
    let work = Worktree::new();
    work.write("config", "the user's\n");
    work.begin().await;
    work.remove("config");
    work.write("config/a.json", "agent\n");
    work.settle().await;
    std::fs::remove_dir_all(work.path("config")).unwrap();

    assert_eq!(
        work.undo(&["config", "config/a.json"]).await,
        json!({"status":"undone","restored":["config"],"skipped":["config/a.json"]})
    );
    assert_eq!(work.read("config").unwrap(), "the user's\n");
    assert_eq!(work.changes(false).await["undone"], true);
}

/// The kept index then names a blob that no commit does.
#[tokio::test]
async fn snapshots_after_git_dropped_what_only_the_kept_index_names() {
    let work = Worktree::new();
    work.edited_turn().await;
    work.write("notes.txt", "the user's\n");
    work.undo(&["tracked.txt"]).await;
    work.git(&["gc", "-q", "--prune=now"]);

    work.begin().await;

    let base = turn_base("rust:s1", "t1");
    let seen = work.git(&["show", &format!("{base}/before:notes.txt")]);
    assert_eq!(seen, "the user's\n");
}

/// A folder swapped for a link would send the write or the removal outside the repository.
#[tokio::test]
async fn never_follows_a_link_out_of_the_worktree() {
    let work = Worktree::new();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("x.txt"), "agent\n").unwrap();
    work.write("dir/x.txt", "before\n");
    work.commit("a folder");
    work.begin().await;
    work.write("dir/x.txt", "agent\n");
    work.write("link.txt", "agent\n");
    work.settle().await;
    std::fs::remove_dir_all(work.path("dir")).unwrap();
    std::os::unix::fs::symlink(outside.path(), work.path("dir")).unwrap();
    work.remove("link.txt");
    std::os::unix::fs::symlink(outside.path().join("x.txt"), work.path("link.txt")).unwrap();

    assert_eq!(
        work.undo(&["dir/x.txt", "link.txt"]).await,
        json!({"status":"undone","restored":[],"skipped":["dir/x.txt","link.txt"]})
    );
    let kept = std::fs::read_to_string(outside.path().join("x.txt")).unwrap();
    assert_eq!(kept, "agent\n");
}

#[tokio::test]
async fn removes_the_folders_a_turn_made_and_keeps_those_before_it() {
    let work = Worktree::new();
    std::fs::create_dir(work.path("logs")).unwrap();
    // Snapshots are timed in whole seconds.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    work.begin().await;
    work.write("made/deep/x.txt", "agent\n");
    work.write("logs/debug.txt", "agent\n");
    work.settle().await;

    work.undo(&["made/deep/x.txt", "logs/debug.txt"]).await;

    assert!(!work.path("made").exists());
    assert!(!work.path("logs/debug.txt").exists());
    assert!(work.path("logs").exists());
}

#[tokio::test]
async fn puts_back_what_the_turn_staged() {
    let work = Worktree::new();
    work.begin().await;
    work.write("tracked.txt", "agent\n");
    work.write("new.txt", "agent\n");
    work.git(&["add", "tracked.txt", "new.txt"]);
    work.git(&["rm", "-q", "gone.txt"]);
    work.settle().await;

    work.undo(&ALL).await;

    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn undoes_in_a_repository_without_a_commit() {
    let work = Worktree {
        dir: tempfile::tempdir().unwrap(),
    };
    work.git(&["init", "-q"]);
    work.begin().await;
    work.write("new.txt", "agent\n");
    work.git(&["add", "new.txt"]);
    work.settle().await;

    assert_eq!(
        work.undo(&["new.txt"]).await,
        json!({"status":"undone","restored":["new.txt"],"skipped":[]})
    );
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn keeps_a_turn_undoable_when_all_it_changed_was_changed_again() {
    let work = Worktree::new();
    work.edited_turn().await;
    work.write("tracked.txt", "edited by the user\n");

    assert_eq!(
        work.undo(&["tracked.txt"]).await,
        json!({"status":"undone","restored":[],"skipped":["tracked.txt"]})
    );
    assert_eq!(work.changes(false).await["undone"], false);
}

#[tokio::test]
async fn touches_no_file_while_the_index_is_locked() {
    let work = Worktree::new();
    work.begin().await;
    work.write("tracked.txt", "agent\n");
    work.git(&["add", "tracked.txt"]);
    work.settle().await;
    work.write(".git/index.lock", "");

    assert!(work.try_undo(&["tracked.txt"]).await.is_err());
    assert_eq!(work.read("tracked.txt").unwrap(), "agent\n");

    work.remove(".git/index.lock");
    work.undo(&["tracked.txt"]).await;
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[tokio::test]
async fn leaves_alone_an_ignored_file_back_where_the_turn_deleted_it() {
    let work = Worktree::new();
    work.write(".gitignore", "*.log\n");
    work.write("build.log", "tracked anyway\n");
    work.git(&["add", "-f", ".gitignore", "build.log"]);
    work.git(&["commit", "-q", "-m", "ignored but tracked"]);
    work.begin().await;
    work.git(&["rm", "-q", "build.log"]);
    work.settle().await;
    work.write("build.log", "written by the user\n");

    assert_eq!(
        work.undo(&["build.log"]).await["skipped"],
        json!(["build.log"])
    );
    assert_eq!(work.read("build.log").unwrap(), "written by the user\n");
}

#[tokio::test]
async fn refuses_to_undo_a_turn_that_shared_the_worktree() {
    let work = Worktree::new();
    work.begin().await;
    work.write("tracked.txt", "both chats\n");
    settle(work.dir.path(), "rust:s1", "t1", true, None)
        .await
        .unwrap();

    assert_eq!(
        work.undo(&["tracked.txt"]).await,
        json!({"status":"refused","reason":"shared"})
    );
    assert_eq!(work.changes(false).await["shared"], true);
    assert_eq!(work.read("tracked.txt").unwrap(), "both chats\n");
}

#[tokio::test]
async fn survives_an_index_it_cannot_use() {
    let work = Worktree::new();
    let index = ".git/organon-checkpoint-index";
    work.write(index, "not an index");
    work.begin().await;
    assert!(!work.path(index).exists(), "dropped, and seeded next time");
    // The other host snapshots here at the same moment.
    work.begin().await;
    work.write(&format!("{index}.lock"), "");
    work.write("tracked.txt", "agent\n");
    work.settle().await;

    assert_eq!(work.changes(false).await["files"][0]["path"], "tracked.txt");
    assert!(work.path(index).exists(), "a locked one is kept");
}

#[tokio::test]
async fn sees_a_same_size_edit_made_in_the_second_the_index_was_written() {
    let work = Worktree::new();
    work.write("tracked.txt", "aaa\n");
    work.git(&["add", "tracked.txt"]);
    work.write("tracked.txt", "bbb\n");

    work.begin().await;

    let base = turn_base("rust:s1", "t1");
    let seen = work.git(&["show", &format!("{base}/before:tracked.txt")]);
    assert_eq!(seen, "bbb\n");
}

#[tokio::test]
async fn reports_the_root_as_the_chats_folder_spells_it() {
    let work = Worktree::new();
    let elsewhere = tempfile::tempdir().unwrap();
    let link = elsewhere.path().join("link");
    std::os::unix::fs::symlink(work.dir.path(), &link).unwrap();
    work.edited_turn().await;

    let seen = changes(&link, &t1(), false).await.unwrap().unwrap();
    assert_eq!(seen.root, link.to_str().unwrap());
}

#[tokio::test]
async fn lists_committed_files_and_refuses_to_undo_them() {
    let work = Worktree::new();
    work.edited_turn().await;
    work.commit("the turn's work");

    assert_eq!(work.changes(false).await["committed"], json!(ALL));
    assert_eq!(
        work.undo(&ALL).await,
        json!({"status":"refused","reason":"head-moved"})
    );
}

#[tokio::test]
async fn finds_a_turn_by_its_tool_calls_after_a_resume() {
    let work = Worktree::new();
    work.begin().await;
    work.write("tracked.txt", "agent\n");
    let anchor = Some(("agent-1".to_owned(), "toolu_1".to_owned()));
    settle(work.dir.path(), "rust:s1", "t1", false, anchor)
        .await
        .unwrap();
    let resumed = |harness: Option<&str>| Turn {
        session: "rust:s2".into(),
        turn: "t9".into(),
        harness_session: harness.map(str::to_owned),
        items: vec!["toolu_0".into(), "toolu_1".into()],
    };
    let cwd = work.dir.path();

    for stranger in [None, Some("agent-2")] {
        let seen = changes(cwd, &resumed(stranger), false).await.unwrap();
        assert!(seen.is_none(), "{stranger:?}");
    }
    let seen = changes(cwd, &resumed(Some("agent-1")), false).await;
    assert_eq!(seen.unwrap().unwrap().files[0].path, "tracked.txt");

    // Undone under the old ID, and read under the new one.
    let turn = Turn {
        harness_session: Some("agent-1".into()),
        items: vec!["toolu_1".into()],
        ..t1()
    };
    undo(cwd, &turn, &["tracked.txt".into()]).await.unwrap();
    let seen = changes(cwd, &resumed(Some("agent-1")), false).await;
    assert!(seen.unwrap().unwrap().undone);
}

#[tokio::test]
async fn gives_up_at_the_deadline_without_leaving_a_lock() {
    let work = Worktree::new();
    work.git(&["config", "filter.slow.clean", "sleep 30; cat"]);
    work.write(".gitattributes", "*.slow filter=slow\n");
    work.write("a.slow", "x");

    let until = Instant::now() + Duration::from_millis(600);
    let taken = begin(work.dir.path(), "rust:s1", "t1", until).await;

    assert!(taken.is_err());
    assert!(until.elapsed() < Duration::from_secs(5));
    assert!(!work.path(".git/organon-checkpoint-index.lock").exists());
}

#[tokio::test]
async fn a_folder_outside_a_repository_has_no_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let until = Instant::now() + GIT_TIMEOUT;
    assert!(!begin(dir.path(), "rust:s1", "t1", until).await.unwrap());
    assert!(changes(dir.path(), &t1(), true).await.unwrap().is_none());
    assert_eq!(
        undo(dir.path(), &t1(), &["a".into()]).await.unwrap(),
        Undo::refused("missing")
    );
}
