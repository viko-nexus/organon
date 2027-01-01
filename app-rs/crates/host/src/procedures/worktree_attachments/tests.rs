use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use base64::Engine;
use serde_json::json;

use super::{Fail, Item, with_suffix, write};
use crate::procedures::{Answer, Caller};
use crate::trpc::Call;

struct Setup {
    _root: tempfile::TempDir,
    root: String,
    source: String,
    worktree: String,
}

fn setup() -> std::io::Result<Setup> {
    let root = tempfile::tempdir()?;
    let path = root.path().to_string_lossy().into_owned();
    let source = format!("{path}/build.dmg");
    std::fs::write(&source, "first")?;
    let worktree = format!("{path}/worktree");
    std::fs::create_dir(&worktree)?;
    Ok(Setup {
        _root: root,
        root: path,
        source,
        worktree,
    })
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn ok(result: Result<serde_json::Value, Fail>) -> serde_json::Value {
    match result {
        Ok(value) => value,
        Err(Fail::BadRequest(message)) => panic!("bad request: {message}"),
        Err(Fail::Io(e)) => panic!("io: {e}"),
    }
}

#[test]
fn copies_paths_and_writes_bytes_in_order_into_a_self_ignoring_dir() -> std::io::Result<()> {
    let s = setup()?;
    let items = [
        Item::Path(s.source.clone()),
        Item::Base64 {
            name: "image.png".into(),
            data: base64::engine::general_purpose::STANDARD.encode("png"),
        },
    ];
    assert_eq!(
        ok(write(&s.worktree, &items)),
        json!({
            "ok": true,
            "paths": [".organon/attachments/build.dmg", ".organon/attachments/image.png"],
        })
    );
    let dir = format!("{}/.organon/attachments", s.worktree);
    assert_eq!(read(format!("{dir}/build.dmg")), "first");
    assert_eq!(read(format!("{dir}/image.png")), "png");
    assert_eq!(read(format!("{dir}/.gitignore")), "*\n");
    Ok(())
}

#[test]
fn never_overwrites_an_earlier_attachment() -> std::io::Result<()> {
    let s = setup()?;
    let items = [Item::Path(s.source.clone())];
    ok(write(&s.worktree, &items));
    std::fs::write(&s.source, "second")?;
    assert_eq!(
        ok(write(&s.worktree, &items)),
        json!({ "ok": true, "paths": [".organon/attachments/build_1.dmg"] })
    );
    let dir = format!("{}/.organon/attachments", s.worktree);
    assert_eq!(read(format!("{dir}/build.dmg")), "first");
    assert_eq!(read(format!("{dir}/build_1.dmg")), "second");
    Ok(())
}

#[test]
fn reports_which_source_is_missing_a_folder_or_unreadable_before_writing_anything()
-> std::io::Result<()> {
    let s = setup()?;
    let locked = format!("{}/locked.txt", s.root);
    std::fs::write(&locked, "secret")?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))?;
    for (source, problem) in [
        (format!("{}/moved.dmg", s.root), "missing"),
        (s.root.clone(), "not-a-file"),
        (locked.clone(), "unreadable"),
    ] {
        let items = [Item::Path(s.source.clone()), Item::Path(source)];
        assert_eq!(
            ok(write(&s.worktree, &items)),
            json!({ "ok": false, "index": 1, "problem": problem })
        );
    }
    assert!(!Path::new(&format!("{}/.organon", s.worktree)).exists());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[test]
fn refuses_a_unc_or_relative_path() -> std::io::Result<()> {
    let s = setup()?;
    for source in ["//server/share/x.png", "relative/x.png"] {
        let refused = write(&s.worktree, &[Item::Path(source.into())]);
        assert!(
            matches!(&refused, Err(Fail::BadRequest(m)) if m.starts_with("Not a local absolute path")),
            "{source}"
        );
    }
    assert!(matches!(
        write("//server/share", &[Item::Path(s.source.clone())]),
        Err(Fail::BadRequest(_))
    ));
    Ok(())
}

#[test]
fn refuses_an_attachments_folder_that_links_out_of_the_worktree() -> std::io::Result<()> {
    for linked in [".organon", ".organon/attachments"] {
        let s = setup()?;
        let outside = format!("{}/outside", s.root);
        std::fs::create_dir(&outside)?;
        let link = format!("{}/{linked}", s.worktree);
        if let Some(parent) = Path::new(&link).parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::os::unix::fs::symlink(&outside, &link)?;
        let refused = write(&s.worktree, &[Item::Path(s.source.clone())]);
        assert!(matches!(refused, Err(Fail::BadRequest(_))), "{linked}");
        assert_eq!(std::fs::read_dir(&outside)?.count(), 0, "{linked}");
    }
    Ok(())
}

#[test]
fn names_follow_the_shared_convention() {
    assert_eq!(with_suffix("build.dmg", 2), "build_2.dmg");
    assert_eq!(with_suffix(".bashrc", 1), ".bashrc_1");
    assert_eq!(with_suffix("README", 1), "README_1");
    let item = Item::Base64 {
        name: "my shot!.png".into(),
        data: String::new(),
    };
    assert_eq!(super::base_name(&item, 0), "my_shot_.png");
    let dots = Item::Base64 {
        name: "..".into(),
        data: String::new(),
    };
    assert_eq!(super::base_name(&dots, 2), "attachment_3");
}

#[tokio::test]
async fn a_relayed_caller_is_refused() {
    let relayed = Caller {
        relayed: true,
        ..Caller::default()
    };
    let call = Call {
        path: "attachments.writeIntoWorktree".into(),
        input: Some(json!({ "json": {
            "worktreePath": "/tmp",
            "items": [{ "kind": "path", "sourcePath": "/etc/hosts" }],
        } })),
    };
    let Answer::Error(shape, _) = super::write_into_worktree(call, relayed).await else {
        panic!("not refused");
    };
    assert_eq!(shape["data"]["code"], "FORBIDDEN");
}
