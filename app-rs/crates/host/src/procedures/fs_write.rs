//! `filesystem` writes (trpc/router/filesystem/filesystem.ts, workspace-fs `fs.ts`):
//! `writeFile`, `createDirectory`, `createUniqueEntry`, `removeEmptyDirectory`,
//! `removeFileIfUnchanged`, `deletePath` and `movePath`.
//!
//! The answers are rebuilt here; every error goes to the original, so its messages (Node's
//! errno text, `WorkspaceFsPathError`'s) reach the client. Each check the original makes before
//! it changes anything is made here first, so a call handed back has changed nothing, or only
//! what the original then does again the same way. `copyPath` stays with the original: no
//! client calls it, and Node's `fs.cp` rules are its own.

use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use base64::Engine;
use serde_json::{Value, json};

use super::filesystem::{blocking, normalize_absolute, workspace_root};
use super::{Answer, Ctx};
use crate::js;
use crate::node_path;
use crate::trpc::{Call, Output};

/// Something the original answers itself: an error, or a case not reproduced here.
struct Hand;

type R<T> = Result<T, Hand>;

fn hand<T>(_: impl Sized) -> R<T> {
    Err(Hand)
}

/// `ELOOP` on macOS, the only platform this host runs on.
const ELOOP: i32 = 62;
/// `ENOTEMPTY` on macOS.
const ENOTEMPTY: i32 = 66;

fn not_found(e: &std::io::Error) -> bool {
    e.kind() == ErrorKind::NotFound
}

/// `fs.rm(path, { recursive: true, force: true })`: only a missing path is not an error.
fn remove_all(path: &str) -> R<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if not_found(&e) => Ok(()),
        Err(_) => Err(Hand),
    }
}

fn text_of(path: &Path) -> R<String> {
    path.to_str().map(str::to_owned).ok_or(Hand)
}

/// `normalizeAbsolutePath`, for absolute paths only (Node resolves others against its own
/// working folder).
fn normalized(path: &str) -> R<String> {
    normalize_absolute(path).ok_or(Hand)
}

/// `isPathWithinRoot`: the same path, or one under it, component by component.
fn within(root: &str, path: &str) -> R<bool> {
    let (root, path) = (normalized(root)?, normalized(path)?);
    let parts = |p: &str| -> Vec<String> {
        p.split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    Ok(parts(&path).starts_with(&parts(&root)))
}

/// `ensureWithinRoot`: the normalized path, or the original's `INVALID_TARGET`.
fn ensure_within(root: &str, path: &str) -> R<String> {
    if within(root, path)? {
        normalized(path)
    } else {
        Err(Hand)
    }
}

fn realpath(path: &str) -> std::io::Result<String> {
    let real = std::fs::canonicalize(path)?;
    real.to_str()
        .map(str::to_owned)
        .ok_or_else(|| std::io::Error::other("not UTF-8"))
}

/// `resolveRealRootPath`.
fn real_root(root: &str) -> R<String> {
    match realpath(root) {
        Ok(real) => normalized(&real),
        Err(_) => normalized(root),
    }
}

fn link_target(path: &str) -> R<String> {
    let target = text_of(&std::fs::read_link(path).map_err(|_| Hand)?)?;
    if node_path::is_absolute(&target) {
        Ok(target)
    } else {
        node_path::resolve(&[&node_path::dirname(path), &target]).ok_or(Hand)
    }
}

/// `assertParentWithinRoot`: the nearest existing ancestor resolves inside the root.
fn assert_parent_within(root: &str, path: &str) -> R<()> {
    let normalized_root = ensure_within(root, root)?;
    let real = real_root(root)?;
    let mut current = node_path::dirname(path);
    while current != node_path::dirname(&current) {
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let target = link_target(&current)?;
                return match realpath(&target) {
                    Ok(t) if within(&real, &normalized(&t)?)? => Ok(()),
                    Ok(_) => Err(Hand),
                    Err(e) if not_found(&e) && within(&normalized_root, &normalized(&target)?)? => {
                        Ok(())
                    }
                    Err(_) => Err(Hand),
                };
            }
            Ok(_) => {
                let parent = realpath(&current).map_err(|_| Hand)?;
                return if within(&real, &normalized(&parent)?)? {
                    Ok(())
                } else {
                    Err(Hand)
                };
            }
            Err(e) if not_found(&e) => current = node_path::dirname(&current),
            Err(_) => return Err(Hand),
        }
    }
    Err(Hand)
}

/// `assertDanglingSymlinkSafe`.
fn assert_dangling_safe(root: &str, path: &str) -> R<()> {
    let normalized_root = ensure_within(root, root)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let target = link_target(path)?;
            if within(&normalized_root, &normalized(&target)?)? {
                Ok(())
            } else {
                Err(Hand)
            }
        }
        Ok(_) => assert_parent_within(root, path),
        Err(e) if not_found(&e) => assert_parent_within(root, path),
        Err(_) => Err(Hand),
    }
}

/// `assertRealpathWithinRoot`.
fn assert_realpath_within(root: &str, path: &str) -> R<()> {
    ensure_within(root, root)?;
    let real = real_root(root)?;
    match realpath(path) {
        Ok(p) if within(&real, &normalized(&p)?)? => Ok(()),
        Ok(_) => Err(Hand),
        Err(e) if not_found(&e) => assert_dangling_safe(root, path),
        Err(_) => Err(Hand),
    }
}

/// `toRevision`: `${mtimeMs}:${size}`.
fn revision(meta: &std::fs::Metadata) -> String {
    node_path::revision(meta)
}

/// `withPathLock`: the folder lock in `os.tmpdir()` that every host shares for one path.
///
/// Rust never waits for a lock someone holds: it hands the call back, and the original waits
/// on its own 5 s clock as it would alone. Waiting here too would let a call time out here,
/// then succeed in the original's second wait. A lock that keeps vanishing (a dangling
/// symlink in its place) is handed back after a few tries; the original then times out.
fn with_path_lock<T>(tmpdir: Option<&str>, target: &str, work: impl FnOnce() -> R<T>) -> R<T> {
    use sha2::Digest;
    const STALE_MS: f64 = 30_000.0;
    const TRIES: usize = 3;
    // A relative folder would resolve against each host's own working folder.
    let tmpdir = tmpdir.filter(|t| node_path::is_absolute(t)).ok_or(Hand)?;
    let hash: String = sha2::Sha256::digest(normalized(target)?.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = node_path::join(&[tmpdir, "organon-workspace-fs-locks", &hash]);
    std::fs::create_dir_all(node_path::dirname(&dir)).map_err(|_| Hand)?;
    let mut tries = 0;
    loop {
        match std::fs::create_dir(&dir) {
            Ok(()) => break,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(Hand),
        }
        tries += 1;
        if tries >= TRIES {
            return Err(Hand);
        }
        match std::fs::metadata(&dir) {
            Ok(meta) if js_now_ms() - node_path::mtime_ms(&meta) > STALE_MS => remove_all(&dir)?,
            Ok(_) => return Err(Hand),
            Err(e) if not_found(&e) => {}
            Err(_) => return Err(Hand),
        }
    }
    let result = work();
    // The original throws when this fails; by then the work is done and cannot be handed
    // back, so a lock that will not go away is left to go stale.
    let _ = remove_all(&dir);
    result
}

fn js_now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

// ── Input ────────────────────────────────────────────────────────────

fn input(call: &Call) -> Option<serde_json::Map<String, Value>> {
    super::input::object(call)
}

fn string(input: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    input.get(key)?.as_str().map(str::to_owned)
}

fn optional_bool(input: &serde_json::Map<String, Value>, key: &str) -> Option<Option<bool>> {
    match input.get(key) {
        None => Some(None),
        Some(Value::Bool(b)) => Some(Some(*b)),
        Some(_) => None,
    }
}

/// The workspace's root and the call's input, or `None` for the original to answer.
async fn prepare(ctx: &Ctx, call: &Call) -> Option<(String, serde_json::Map<String, Value>)> {
    let input = input(call)?;
    let id = string(&input, "workspaceId")?;
    let root = workspace_root(ctx, id).await?;
    Some((root, input))
}

fn answer(found: Option<Value>) -> Answer {
    found.map_or(Answer::Original, |v| Answer::Value(Output::json(v)))
}

// ── writeFile ────────────────────────────────────────────────────────

/// `contentToBuffer`: UTF-8 text, or canonical base64 (Node reads other base64 more loosely,
/// so that is the original's to read).
fn content(input: &serde_json::Map<String, Value>) -> Option<Vec<u8>> {
    let encoding = match input.get("encoding") {
        None => None,
        Some(Value::String(e)) => Some(e.to_ascii_lowercase()),
        Some(_) => return None,
    };
    match input.get("content")? {
        // Node's `Buffer.from(text, encoding)`; other encodings are the original's.
        Value::String(text) => match encoding.as_deref() {
            None | Some("utf8" | "utf-8") => Some(text.as_bytes().to_vec()),
            Some(_) => None,
        },
        // The bytes are a `Uint8Array` by then, so `encoding` is not read.
        Value::Object(object) => {
            if object.get("kind")? != "base64" {
                return None;
            }
            let data = object.get("data")?.as_str()?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .ok()?;
            (base64::engine::general_purpose::STANDARD.encode(&bytes) == data).then_some(bytes)
        }
        _ => None,
    }
}

/// `writeAtomically`: a temporary file beside the real target, its mode copied, then a rename.
fn write_atomically(target: &str, bytes: &[u8]) -> R<()> {
    let real = match realpath(target) {
        Ok(real) => real,
        Err(e) if not_found(&e) || e.raw_os_error() == Some(ELOOP) => target.to_owned(),
        Err(_) => return Err(Hand),
    };
    let temp = format!("{real}.organon-tmp-{}", js::random_uuid().ok_or(Hand)?);
    let mode = match std::fs::metadata(&real) {
        Ok(meta) => Some(meta.permissions().mode()),
        Err(e) if not_found(&e) => None,
        Err(_) => return Err(Hand),
    };
    let done = std::fs::write(&temp, bytes)
        .and_then(|()| match mode {
            Some(mode) => std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(mode)),
            None => Ok(()),
        })
        .and_then(|()| std::fs::rename(&temp, &real));
    let _ = std::fs::remove_file(&temp);
    done.map_err(|_| Hand)
}

fn write_file_at(
    tmpdir: Option<&str>,
    target: &str,
    bytes: &[u8],
    create: bool,
    overwrite: bool,
    if_match: Option<&str>,
) -> R<Value> {
    let execute = || -> R<Value> {
        if let Some(expected) = if_match {
            match std::fs::metadata(target) {
                Ok(meta) => {
                    let current = revision(&meta);
                    if current != expected {
                        return Ok(
                            json!({ "ok": false, "reason": "conflict", "currentRevision": current }),
                        );
                    }
                }
                Err(e) if not_found(&e) => {
                    return Ok(json!({ "ok": false, "reason": "conflict", "currentRevision": "" }));
                }
                Err(_) => return Err(Hand),
            }
        }
        if create && !overwrite {
            use std::io::Write;
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
            {
                Ok(mut file) => {
                    if file.write_all(bytes).is_err() {
                        // Hand back what was there before: nothing.
                        drop(file);
                        let _ = std::fs::remove_file(target);
                        return Err(Hand);
                    }
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    return Ok(json!({ "ok": false, "reason": "exists" }));
                }
                Err(_) => return Err(Hand),
            }
            let meta = std::fs::metadata(target).map_err(|_| Hand)?;
            return Ok(json!({ "ok": true, "revision": revision(&meta) }));
        }
        if !create && overwrite {
            match std::fs::metadata(target) {
                Ok(_) => {}
                Err(e) if not_found(&e) => {
                    return Ok(json!({ "ok": false, "reason": "not-found" }));
                }
                Err(_) => return Err(Hand),
            }
        }
        write_atomically(target, bytes)?;
        let meta = std::fs::metadata(target).map_err(|_| Hand)?;
        Ok(json!({ "ok": true, "revision": revision(&meta) }))
    };
    match if_match {
        Some(_) => with_path_lock(tmpdir, target, execute),
        None => execute(),
    }
}

pub async fn write_file(ctx: Ctx, call: Call) -> Answer {
    let Some((_, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let tmpdir = ctx.tmpdir.clone();
    let (Some(path), Some(bytes)) = (string(&input, "absolutePath"), content(&input)) else {
        return Answer::Original;
    };
    let options = match input.get("options") {
        None => Some((true, true)),
        Some(Value::Object(o)) => match (o.get("create"), o.get("overwrite")) {
            (Some(Value::Bool(c)), Some(Value::Bool(w))) => Some((*c, *w)),
            _ => None,
        },
        Some(_) => None,
    };
    let if_match = match input.get("precondition") {
        None => Some(None),
        Some(Value::Object(p)) => p
            .get("ifMatch")
            .and_then(Value::as_str)
            .map(|s| Some(s.to_owned())),
        Some(_) => None,
    };
    // Both false is the original's plain error.
    let (Some((create, overwrite)), Some(if_match)) = (options.filter(|(c, w)| *c || *w), if_match)
    else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let target = normalized(&path).ok()?;
            write_file_at(
                tmpdir.as_deref(),
                &target,
                &bytes,
                create,
                overwrite,
                if_match.as_deref(),
            )
            .ok()
        })
        .await,
    )
}

// ── createDirectory, createUniqueEntry ───────────────────────────────

pub async fn create_directory(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let (Some(path), Some(recursive)) = (
        string(&input, "absolutePath"),
        optional_bool(&input, "recursive"),
    ) else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let target = ensure_within(&root, &path)?;
                assert_realpath_within(&root, &target)?;
                let made = if recursive == Some(true) {
                    std::fs::create_dir_all(&target)
                } else {
                    std::fs::create_dir(&target)
                };
                match made {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        let meta = std::fs::symlink_metadata(&target).map_err(|_| Hand)?;
                        if !meta.is_dir() {
                            return hand(e);
                        }
                    }
                    Err(_) => return Err(Hand),
                }
                Ok(json!({ "absolutePath": target, "kind": "directory" }))
            };
            run().ok()
        })
        .await,
    )
}

/// `CREATE_UNIQUE_MAX_ATTEMPTS`.
const UNIQUE_ATTEMPTS: usize = 100;

/// `isValidLeafName`.
fn is_leaf_name(name: &str) -> bool {
    !js::trim(name).is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

pub async fn create_unique_entry(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let (Some(parent), Some(base), Some(kind)) = (
        string(&input, "parentAbsolutePath"),
        string(&input, "baseName"),
        string(&input, "kind").filter(|k| k == "directory" || k == "file"),
    ) else {
        return Answer::Original;
    };
    if !is_leaf_name(&base) {
        return answer(Some(json!({ "ok": false, "reason": "invalid-name" })));
    }
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let parent = ensure_within(&root, &parent)?;
                assert_realpath_within(&root, &parent)?;
                for attempt in 0..UNIQUE_ATTEMPTS {
                    let name = if attempt == 0 {
                        base.clone()
                    } else {
                        format!("{base}-{}", attempt + 1)
                    };
                    let target = ensure_within(&root, &node_path::join(&[&parent, &name]))?;
                    if kind == "directory" {
                        match std::fs::create_dir(&target) {
                            Ok(()) => {
                                return Ok(
                                    json!({ "ok": true, "absolutePath": target, "name": name }),
                                );
                            }
                            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                            Err(_) => return Err(Hand),
                        }
                    }
                    match std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&target)
                    {
                        Ok(_) => {
                            let meta = std::fs::metadata(&target).map_err(|_| Hand)?;
                            return Ok(json!({
                                "ok": true, "absolutePath": target, "name": name,
                                "revision": revision(&meta),
                            }));
                        }
                        Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                        Err(_) => return Err(Hand),
                    }
                }
                Ok(json!({ "ok": false, "reason": "exhausted" }))
            };
            run().ok()
        })
        .await,
    )
}

// ── Removing ─────────────────────────────────────────────────────────

/// The target of a removal: never the root itself, always inside it.
fn removal_target(root: &str, path: &str) -> R<String> {
    if normalized(path)? == normalized(root)? {
        return Err(Hand);
    }
    ensure_within(root, path)
}

pub async fn remove_empty_directory(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let Some(path) = string(&input, "absolutePath") else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let target = removal_target(&root, &path)?;
                let meta = match std::fs::symlink_metadata(&target) {
                    Ok(meta) => meta,
                    Err(e) if not_found(&e) => return Ok(json!({ "ok": true })),
                    Err(_) => return Err(Hand),
                };
                if !meta.is_dir() {
                    return Ok(json!({ "ok": false, "reason": "wrong-type" }));
                }
                assert_realpath_within(&root, &target)?;
                match std::fs::remove_dir(&target) {
                    Ok(()) => Ok(json!({ "ok": true })),
                    Err(e) if not_found(&e) => Ok(json!({ "ok": true })),
                    // ENOTEMPTY, or EEXIST where a platform reports that.
                    Err(e)
                        if e.raw_os_error() == Some(ENOTEMPTY)
                            || e.kind() == ErrorKind::AlreadyExists =>
                    {
                        Ok(json!({ "ok": false, "reason": "not-empty" }))
                    }
                    Err(_) => Err(Hand),
                }
            };
            run().ok()
        })
        .await,
    )
}

pub async fn remove_file_if_unchanged(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let tmpdir = ctx.tmpdir.clone();
    let (Some(path), Some(expected)) = (string(&input, "absolutePath"), string(&input, "revision"))
    else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let target = removal_target(&root, &path)?;
                with_path_lock(tmpdir.as_deref(), &target, || {
                    let meta = match std::fs::symlink_metadata(&target) {
                        Ok(meta) => meta,
                        Err(e) if not_found(&e) => return Ok(json!({ "ok": true })),
                        Err(_) => return Err(Hand),
                    };
                    if !meta.is_file() {
                        return Ok(json!({ "ok": false, "reason": "wrong-type" }));
                    }
                    if revision(&meta) != expected {
                        return Ok(json!({ "ok": false, "reason": "modified" }));
                    }
                    assert_realpath_within(&root, &target)?;
                    match std::fs::remove_file(&target) {
                        Ok(()) => Ok(json!({ "ok": true })),
                        Err(e) if not_found(&e) => Ok(json!({ "ok": true })),
                        Err(_) => Err(Hand),
                    }
                })
            };
            run().ok()
        })
        .await,
    )
}

pub async fn delete_path(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    // `permanent` changes nothing here: host-service passes no `trashItem`, so every delete
    // is permanent (a known gap of the original, kept as it is).
    let (Some(path), Some(_)) = (
        string(&input, "absolutePath"),
        optional_bool(&input, "permanent"),
    ) else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let target = removal_target(&root, &path)?;
                let meta = match std::fs::symlink_metadata(&target) {
                    Ok(meta) => meta,
                    Err(e) if not_found(&e) => return Ok(json!({ "absolutePath": target })),
                    Err(_) => return Err(Hand),
                };
                if meta.file_type().is_symlink() {
                    std::fs::remove_file(&target).map_err(|_| Hand)?;
                    return Ok(json!({ "absolutePath": target }));
                }
                assert_realpath_within(&root, &target)?;
                if meta.is_dir() {
                    remove_all(&target)?;
                } else {
                    match std::fs::remove_file(&target) {
                        Ok(()) => {}
                        // `force: true`.
                        Err(e) if not_found(&e) => {}
                        Err(_) => return Err(Hand),
                    }
                }
                Ok(json!({ "absolutePath": target }))
            };
            run().ok()
        })
        .await,
    )
}

// ── movePath ─────────────────────────────────────────────────────────

/// `isCaseOnlyRenameOfSameEntry`: on a case-insensitive volume the destination is the source.
/// ASCII paths only: JavaScript's `toLowerCase` and Rust's may follow different Unicode
/// versions, so other paths are the original's to judge.
fn case_only_rename(source: &str, destination: &str) -> R<bool> {
    if !source.is_ascii() || !destination.is_ascii() {
        return Err(Hand);
    }
    if source == destination || !source.eq_ignore_ascii_case(destination) {
        return Ok(false);
    }
    let names: Vec<String> = std::fs::read_dir(node_path::dirname(destination))
        .map_err(|_| Hand)?
        .map(|e| {
            e.map_err(|_| Hand)
                .and_then(|e| e.file_name().into_string().map_err(|_| Hand))
        })
        .collect::<R<_>>()?;
    let base = |p: &str| js::basename(p);
    Ok(names.contains(&base(source)) && !names.contains(&base(destination)))
}

pub async fn move_path(ctx: Ctx, call: Call) -> Answer {
    let Some((root, input)) = prepare(&ctx, &call).await else {
        return Answer::Original;
    };
    let (Some(from), Some(to)) = (
        string(&input, "sourceAbsolutePath"),
        string(&input, "destinationAbsolutePath"),
    ) else {
        return Answer::Original;
    };
    answer(
        blocking(move || {
            let run = || -> R<Value> {
                let source = ensure_within(&root, &from)?;
                let destination = ensure_within(&root, &to)?;
                match std::fs::metadata(&destination) {
                    Ok(_) if case_only_rename(&source, &destination)? => {}
                    Ok(_) => return Err(Hand),
                    Err(e) if not_found(&e) => {}
                    Err(_) => return Err(Hand),
                }
                std::fs::rename(&source, &destination).map_err(|_| Hand)?;
                Ok(json!({ "fromAbsolutePath": source, "toAbsolutePath": destination }))
            };
            run().ok()
        })
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn paths_are_within_a_root_by_whole_components() {
        let w = |r: &str, p: &str| within(r, p).ok();
        assert_eq!(w("/a/b", "/a/b"), Some(true));
        assert_eq!(w("/a/b", "/a/b/c"), Some(true));
        assert_eq!(w("/a/b", "/a/b/../c"), Some(false));
        assert_eq!(w("/a/b", "/a/bc"), Some(false));
        assert_eq!(w("/a/b", "/a/b/..c"), Some(true));
        assert_eq!(w("/", "/x"), Some(true));
        assert_eq!(w("/a", "relative"), None);
    }

    #[test]
    fn leaf_names_follow_is_valid_leaf_name() {
        for ok in ["Untitled", "a.txt", "...", " x "] {
            assert!(is_leaf_name(ok), "{ok}");
        }
        for bad in ["", "  ", ".", "..", "a/b", "a\\b", "a\0b", "\u{a0}"] {
            assert!(!is_leaf_name(bad), "{bad:?}");
        }
    }

    fn lock_dir(tmp: &Path, target: &str) -> std::path::PathBuf {
        use sha2::Digest;
        let hash: String = sha2::Sha256::digest(target.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        tmp.join("organon-workspace-fs-locks").join(hash)
    }

    #[test]
    fn a_held_lock_is_handed_back_and_a_stale_one_taken() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let tmp = dir.path().to_string_lossy().into_owned();
        let target = "/some/file.txt";
        let held = lock_dir(dir.path(), target);

        // Free: taken, held while the work runs, released after.
        let ran = with_path_lock(Some(&tmp), target, || Ok(held.exists()))
            .map_err(|_| "free lock".to_owned())?;
        assert!(ran, "the lock is held while the work runs");
        assert!(!held.exists(), "released after the work");

        // Held by someone else: handed back at once, the work not run, the lock left alone.
        std::fs::create_dir_all(&held).map_err(|e| e.to_string())?;
        let started = Instant::now();
        let mut ran = false;
        let taken = with_path_lock(Some(&tmp), target, || {
            ran = true;
            Ok(())
        });
        assert!(taken.is_err() && !ran);
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(held.exists());

        // Left behind over 30 s ago: taken over.
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        std::fs::File::open(&held)
            .and_then(|f| f.set_modified(old))
            .map_err(|e| e.to_string())?;
        let ran =
            with_path_lock(Some(&tmp), target, || Ok(1)).map_err(|_| "stale lock".to_owned())?;
        assert_eq!(ran, 1);
        assert!(!held.exists());

        // A dangling symlink in its place: handed back, not a busy loop.
        std::os::unix::fs::symlink("/nowhere/at/all", &held).map_err(|e| e.to_string())?;
        assert!(with_path_lock(Some(&tmp), target, || Ok(())).is_err());

        // No usable temporary folder: handed back.
        assert!(with_path_lock(None, target, || Ok(())).is_err());
        assert!(with_path_lock(Some("rel"), target, || Ok(())).is_err());
        Ok(())
    }

    #[test]
    fn symlinks_may_not_lead_out_of_the_root() -> Result<(), String> {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let base = realpath(&dir.path().to_string_lossy()).map_err(|e| e.to_string())?;
        let root = format!("{base}/root");
        let outside = format!("{base}/outside");
        let io = |r: std::io::Result<()>| r.map_err(|e| e.to_string());
        io(std::fs::create_dir_all(format!("{root}/dir")))?;
        io(std::fs::create_dir_all(&outside))?;
        io(std::fs::write(format!("{root}/a.txt"), "a"))?;
        io(symlink(format!("{root}/a.txt"), format!("{root}/link-in")))?;
        io(symlink(&outside, format!("{root}/link-out")))?;
        io(symlink("missing", format!("{root}/dangling-in")))?;
        io(symlink(
            format!("{outside}/missing"),
            format!("{root}/dangling-out"),
        ))?;
        let check = |p: &str| assert_realpath_within(&root, &format!("{root}/{p}")).is_ok();
        assert!(check("a.txt"));
        assert!(check("dir"));
        assert!(check("new/deeper/file"));
        assert!(check("link-in"));
        assert!(check("dangling-in"));
        assert!(!check("link-out"));
        assert!(!check("link-out/new"));
        assert!(!check("dangling-out"));
        assert!(!check("dangling-out/new"));
        Ok(())
    }

    #[test]
    fn os_tmpdir_drops_one_trailing_slash() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        let tmp = |pairs| super::super::Ctx::from_env(env(pairs)).tmpdir;
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(
            tmp(&[("TMPDIR", "/var/folders/x/T/")]),
            some("/var/folders/x/T")
        );
        assert_eq!(tmp(&[("TMPDIR", ""), ("TMP", "/t//")]), some("/t/"));
        assert_eq!(tmp(&[("TEMP", "/")]), some("/"));
        assert_eq!(tmp(&[]), some("/tmp"));
    }

    #[test]
    fn base64_content_must_be_canonical() {
        let map = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert_eq!(
            content(&map(json!({ "content": "héllo" }))),
            Some("héllo".as_bytes().to_vec())
        );
        assert_eq!(
            content(&map(json!({ "content": "x", "encoding": "UTF8" }))),
            Some(b"x".to_vec())
        );
        assert_eq!(
            content(&map(json!({ "content": "x", "encoding": "latin1" }))),
            None
        );
        assert_eq!(
            content(&map(
                json!({ "content": { "kind": "base64", "data": "aGk=" } })
            )),
            Some(b"hi".to_vec())
        );
        assert_eq!(
            content(&map(
                json!({ "content": { "kind": "base64", "data": "aGk" } })
            )),
            None
        );
        assert_eq!(
            content(&map(json!({ "content": { "kind": "hex", "data": "00" } }))),
            None
        );
    }
}
