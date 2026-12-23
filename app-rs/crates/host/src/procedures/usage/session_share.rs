//! `session-share.ts` (trpc/router/usage), phase 13 step 6-3c-2b: a secondary profile's session
//! state shared with its provider's default home through symlinks, so every login sees one
//! `--resume` history. `usage.setDefaultAccount` and `usage.prepareAccount` of a profile run it
//! (6-3c-2c).
//!
//! Each step runs as the original's does, best effort: an error stops that entry only, and the
//! next provision retries it.

use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

use super::{canonical, join};
use crate::node_path;

/// What one provider keeps that is safe to share (`SessionShareSpec`).
pub(super) struct Spec {
    dirs: &'static [&'static str],
    history_files: &'static [&'static str],
    provider_homes: &'static [&'static str],
}

pub(super) const CLAUDE_SHARE: Spec = Spec {
    dirs: &[
        "projects",
        "sessions",
        "session-env",
        "file-history",
        "shell-snapshots",
        "todos",
        "paste-cache",
        "tasks",
        "plans",
        "transcripts",
    ],
    history_files: &["history.jsonl"],
    provider_homes: &[".claude", ".config/claude"],
};

pub(super) const CODEX_SHARE: Spec = Spec {
    dirs: &["sessions", "archived_sessions", "shell_snapshots"],
    history_files: &["history.jsonl"],
    provider_homes: &[],
};

const MERGE_SUFFIX: &str = ".organon-merge";
const HISTORY_OFFSET_SUFFIX: &str = ".offset";

/// A relative path, which the original resolves against its own working directory.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Relative;

/// `shareSessionState`. `Err` before anything is touched when a path is relative; `home` is
/// `os.homedir()`.
pub(super) fn share_session_state(
    config_dir: &str,
    main_home: &str,
    home: &str,
    spec: &Spec,
) -> Result<(), Relative> {
    if ![config_dir, main_home, home]
        .iter()
        .all(|p| node_path::is_absolute(p))
    {
        return Err(Relative);
    }
    let Some(profile) = shareable_profile_dir(config_dir, main_home, home, spec.provider_homes)
    else {
        return Ok(());
    };
    let main = node_path::resolve(&[main_home]).ok_or(Relative)?;
    for name in spec.dirs {
        let _ = merge_and_link_session_dir(&profile, &main, name, same_filesystem);
    }
    for name in spec.history_files {
        let _ = merge_and_link_history(&profile, &main, name);
    }
    Ok(())
}

/// Whether every name the share would move is UTF-8, read before it writes: the session
/// folders' trees. A name the port cannot spell there fails its whole step, where the original
/// fails only that entry.
pub(super) fn names_readable(config_dir: &str, main_home: &str, home: &str, spec: &Spec) -> bool {
    fn utf8_tree(dir: &str) -> bool {
        let Ok(list) = std::fs::read_dir(dir) else {
            return true;
        };
        list.flatten()
            .all(|entry| match entry.file_name().into_string() {
                Err(_) => false,
                Ok(name) => {
                    !entry.file_type().is_ok_and(|t| t.is_dir()) || utf8_tree(&join(&[dir, &name]))
                }
            })
    }
    let Some(profile) = shareable_profile_dir(config_dir, main_home, home, spec.provider_homes)
    else {
        return true;
    };
    spec.dirs.iter().all(|name| {
        let src = join(&[&profile, name]);
        [format!("{src}{MERGE_SUFFIX}"), src]
            .iter()
            .all(|dir| lstat(dir).is_none_or(|i| !i.is_dir()) || utf8_tree(dir))
    })
}

/// `shareableProfileDir`: the profile's real path, or `None` when it is a default home.
fn shareable_profile_dir(
    config_dir: &str,
    main_home: &str,
    home: &str,
    provider_homes: &[&str],
) -> Option<String> {
    let resolved = canonical(config_dir)?;
    let mut excluded = vec![home.to_owned(), join(&[home, ".config"])];
    excluded.extend(provider_homes.iter().map(|r| join(&[home, r])));
    excluded.push(main_home.to_owned());
    let excluded: Vec<Option<String>> = excluded.iter().map(|p| canonical(p)).collect();
    (!excluded.contains(&Some(resolved.clone()))).then_some(resolved)
}

fn lstat(path: &str) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(path).ok()
}

/// `sameFilesystem`: renames are atomic only within one device.
fn same_filesystem(left: &str, right: &str) -> bool {
    match (std::fs::metadata(left), std::fs::metadata(right)) {
        (Ok(l), Ok(r)) => l.dev() == r.dev(),
        _ => false,
    }
}

/// `readdirSync(dir, { withFileTypes: true })` in libuv's order (byte order of the names). A
/// name that is not UTF-8 fails, as the original's decoded name names no file.
fn entries(dir: &str) -> std::io::Result<Vec<(String, std::fs::FileType)>> {
    listing(dir, false)
}

/// [`entries`], with `skip_odd` leaving out the names that are not UTF-8 instead of failing.
fn listing(dir: &str, skip_odd: bool) -> std::io::Result<Vec<(String, std::fs::FileType)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) if skip_odd => continue,
            Err(_) => return Err(std::io::Error::other("a name that is not UTF-8")),
        };
        out.push((name, entry.file_type()?));
    }
    out.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok(out)
}

/// `moveTreeInto`: every file under `src` into `dst`; a path `dst` has already stays behind.
fn move_tree_into(src: &str, dst: &str) -> std::io::Result<()> {
    for (name, kind) in entries(src)? {
        let (from, to) = (join(&[src, &name]), join(&[dst, &name]));
        let existing = lstat(&to);
        if kind.is_dir() {
            match existing {
                None => std::fs::rename(&from, &to)?,
                Some(info) if info.is_dir() => move_tree_into(&from, &to)?,
                Some(_) => {}
            }
        } else if existing.is_none() {
            std::fs::rename(&from, &to)?;
        }
    }
    // Conflicts remain: the leftovers stay for the next run.
    let _ = std::fs::remove_dir(src);
    Ok(())
}

/// `mergeAndLinkSessionDir`.
fn merge_and_link_session_dir(
    profile: &str,
    main: &str,
    name: &str,
    on_same_filesystem: fn(&str, &str) -> bool,
) -> std::io::Result<()> {
    let (src, dst) = (join(&[profile, name]), join(&[main, name]));
    let pending = format!("{src}{MERGE_SUFFIX}");
    if lstat(&pending).is_some_and(|i| i.is_dir()) {
        std::fs::create_dir_all(&dst)?;
        if !on_same_filesystem(&pending, &dst) {
            if lstat(&src).is_none() {
                std::fs::rename(&pending, &src)?;
            }
            return Ok(());
        }
        move_tree_into(&pending, &dst)?;
    }
    let info = lstat(&src);
    if info
        .as_ref()
        .is_some_and(|i| i.file_type().is_symlink() || !i.is_dir())
    {
        return Ok(());
    }
    std::fs::create_dir_all(&dst)?;
    if info.is_none() {
        return std::os::unix::fs::symlink(&dst, &src);
    }
    if !on_same_filesystem(&src, &dst) {
        eprintln!("[host-service] leaving {src} unshared because {dst} is on another filesystem");
        return Ok(());
    }
    std::fs::rename(&src, &pending)?;
    if std::os::unix::fs::symlink(&dst, &src).is_err() {
        // A live CLI made the folder again in the gap: put it back.
        return move_tree_into(&pending, &src);
    }
    move_tree_into(&pending, &dst)
}

/// `historyPendingPaths`: `<name>.organon-merge` and its numbered captures, oldest first.
fn history_pending_paths(profile: &str, name: &str) -> std::io::Result<Vec<String>> {
    let prefix = format!("{name}{MERGE_SUFFIX}");
    // A name that is not UTF-8 cannot match the prefix.
    let mut pending: Vec<(f64, String)> = listing(profile, true)?
        .into_iter()
        .filter(|(_, kind)| kind.is_file())
        .filter_map(|(entry, _)| {
            if entry == prefix {
                return Some((0.0, entry));
            }
            let digits = entry.strip_prefix(&prefix)?.strip_prefix('-')?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let generation = digits.parse::<f64>().unwrap_or(f64::INFINITY);
            Some((generation, entry))
        })
        .collect();
    pending.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(pending
        .into_iter()
        .map(|(_, entry)| join(&[profile, &entry]))
        .collect())
}

fn next_history_pending_path(src: &str) -> String {
    let base = format!("{src}{MERGE_SUFFIX}");
    if lstat(&base).is_none() {
        return base;
    }
    (1u64..)
        .map(|generation| format!("{base}-{generation}"))
        .find(|candidate| lstat(candidate).is_none())
        .unwrap_or(base)
}

/// `Number.parseInt(text, 10)` kept only when it is a safe integer in `0..=length`, else 0.
fn read_history_offset(pending: &str, length: usize) -> usize {
    let Ok(bytes) = std::fs::read(format!("{pending}{HISTORY_OFFSET_SUFFIX}")) else {
        return 0;
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches(crate::js::is_space);
    let text = text.strip_prefix('+').unwrap_or(text);
    let digits: &str = &text[..text.bytes().take_while(u8::is_ascii_digit).count()];
    // "-0" parses to -0, which counts as 0; any other negative number is refused.
    if digits.is_empty() || text.starts_with('-') {
        return 0;
    }
    match digits.parse::<u64>() {
        Ok(n) if n < (1 << 53) && n <= length as u64 => n as usize,
        _ => 0,
    }
}

/// `drainPendingHistory`: the bytes not imported yet, then the cursor. The pending file stays,
/// so a write through an old handle is drained next time.
fn drain_pending_history(pending: &str, dst: &str) -> std::io::Result<()> {
    let content = std::fs::read(pending)?;
    let offset = read_history_offset(pending, content.len());
    append_history_records(dst, &content[offset..])?;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(format!("{pending}{HISTORY_OFFSET_SUFFIX}"))?
        .write_all(format!("{}\n", content.len()).as_bytes())
}

/// `appendHistoryRecords`: a newline first when the target's last record has none.
fn append_history_records(dst: &str, content: &[u8]) -> std::io::Result<()> {
    if content.is_empty() {
        return Ok(());
    }
    let last_byte = || -> std::io::Result<Option<u8>> {
        let size = std::fs::metadata(dst)?.len();
        if size == 0 {
            return Ok(None);
        }
        let mut file = std::fs::File::open(dst)?;
        file.seek(SeekFrom::Start(size - 1))?;
        let mut tail = [0u8; 1];
        let read = file.read(&mut tail)?;
        // A short read leaves the zeroed buffer, as `readSync` does.
        Ok(Some(if read == 1 { tail[0] } else { 0 }))
    };
    let separator = matches!(last_byte(), Ok(Some(b)) if b != b'\n');
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o666)
        .open(dst)?;
    let mut bytes = Vec::with_capacity(content.len() + 1);
    if separator {
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(content);
    file.write_all(&bytes)
}

/// `mergeAndLinkHistory`.
fn merge_and_link_history(profile: &str, main: &str, name: &str) -> std::io::Result<()> {
    let (src, dst) = (join(&[profile, name]), join(&[main, name]));
    std::fs::create_dir_all(main)?;
    if lstat(&dst).is_none() {
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o666)
            .open(&dst)?;
    }
    for pending in history_pending_paths(profile, name)? {
        drain_pending_history(&pending, &dst)?;
    }
    let info = lstat(&src);
    if info
        .as_ref()
        .is_some_and(|i| i.file_type().is_symlink() || !i.is_file())
    {
        return Ok(());
    }
    if info.is_none() {
        return std::os::unix::fs::symlink(&dst, &src);
    }
    let pending = next_history_pending_path(&src);
    std::fs::rename(&src, &pending)?;
    if std::os::unix::fs::symlink(&dst, &src).is_err() {
        return std::fs::rename(&pending, &src);
    }
    drain_pending_history(&pending, &dst)
}

#[cfg(test)]
mod tests;
