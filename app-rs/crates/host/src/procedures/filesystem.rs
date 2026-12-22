//! `filesystem` reads (trpc/router/filesystem, workspace-fs `fs.ts`): `listDirectory`,
//! `readFile`, `getMetadata`, `statPath` and `browseHost`.
//!
//! Only answers are rebuilt here. Every error, and every input Rust does not check itself,
//! goes to the original, so its own messages (Node's errno text included) reach the client.

use std::cmp::Ordering;
use std::os::unix::fs::{FileExt, MetadataExt};

use base64::Engine;
use serde_json::{Value, json};

use super::workspace::{find_workspace, input_string, text};
use super::{Answer, Ctx, read_db};
use crate::js;
use crate::node_path;
use crate::trpc::{Call, Output};

/// `buffer.constants.MAX_STRING_LENGTH` in Electron 44's V8.
const MAX_READ_BYTES: u64 = 536_870_888;

/// The workspace's root, or `None` when it does not exist (the original's NOT_FOUND).
pub(super) async fn workspace_root(ctx: &Ctx, id: String) -> Option<String> {
    let row = read_db(ctx, move |conn| find_workspace(conn, &id)).await??;
    text(&row, "worktreePath").map(str::to_owned)
}

/// `normalizeAbsolutePath`: `normalize(resolve(path))`, for absolute input only.
pub(super) fn normalize_absolute(path: &str) -> Option<String> {
    node_path::resolve(&[path]).map(|p| node_path::normalize(&p))
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(work).await.ok().flatten()
}

fn kind_of(file_type: std::fs::FileType) -> &'static str {
    if file_type.is_dir() {
        "directory"
    } else if file_type.is_symlink() {
        "symlink"
    } else if file_type.is_file() {
        "file"
    } else {
        "other"
    }
}

pub async fn list_directory(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(path)) = (
        input_string(&call, "workspaceId"),
        input_string(&call, "absolutePath"),
    ) else {
        return Answer::Original;
    };
    if workspace_root(&ctx, id).await.is_none() {
        return Answer::Original;
    }
    let Some(target) = normalize_absolute(&path) else {
        return Answer::Original;
    };
    let listed = blocking(move || {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&target).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let absolute = node_path::join(&[&target, &name]);
            let mut kind = kind_of(entry.file_type().ok()?);
            if kind == "symlink"
                && let Ok(meta) = std::fs::metadata(&absolute)
            {
                if meta.is_dir() {
                    kind = "directory";
                } else if meta.is_file() {
                    kind = "file";
                }
            }
            entries.push((absolute, name, kind));
        }
        entries.sort_by(|a, b| match (a.2 == "directory", b.2 == "directory") {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => js::locale_compare(&a.1, &b.1),
        });
        Some(entries)
    })
    .await;
    let Some(entries) = listed else {
        return Answer::Original;
    };
    let entries: Vec<Value> = entries
        .into_iter()
        .map(|(absolute, name, kind)| json!({ "absolutePath": absolute, "name": name, "kind": kind }))
        .collect();
    Answer::Value(Output::json(json!({ "entries": entries })))
}

/// A non-negative whole number in the input, or `Err` for anything else.
fn optional_count(call: &Call, key: &str) -> Result<Option<u64>, ()> {
    match super::input::plain(call)?.as_ref().and_then(|i| i.get(key)) {
        None => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or(()),
    }
}

pub async fn read_file(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(path)) = (
        input_string(&call, "workspaceId"),
        input_string(&call, "absolutePath"),
    ) else {
        return Answer::Original;
    };
    let (Ok(offset), Ok(max_bytes)) = (
        optional_count(&call, "offset"),
        optional_count(&call, "maxBytes"),
    ) else {
        return Answer::Original;
    };
    let Ok(input) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let as_text = match input.as_ref().and_then(|i| i.get("encoding")) {
        None => false,
        Some(Value::String(e)) if matches!(e.to_ascii_lowercase().as_str(), "utf8" | "utf-8") => {
            true
        }
        Some(_) => return Answer::Original,
    };
    if workspace_root(&ctx, id).await.is_none() {
        return Answer::Original;
    }
    let Some(target) = normalize_absolute(&path) else {
        return Answer::Original;
    };
    let read = blocking(move || {
        let file = std::fs::File::open(&target).ok()?;
        let meta = file.metadata().ok()?;
        let revision = node_path::revision(&meta);
        let start = offset.unwrap_or(0);
        let remaining = meta.len().saturating_sub(start);
        let limit = max_bytes.unwrap_or(MAX_READ_BYTES).min(MAX_READ_BYTES);
        let attempt = (limit + 1).min(remaining);
        let mut buffer = vec![0u8; usize::try_from(attempt).ok()?];
        let read = file.read_at(&mut buffer, start).ok()? as u64;
        let actual = read.min(limit);
        buffer.truncate(usize::try_from(actual).ok()?);
        Some((buffer, actual, read > limit, revision))
    })
    .await;
    let Some((bytes, byte_length, exceeded, revision)) = read else {
        return Answer::Original;
    };
    let (kind, content) = if as_text {
        ("text", String::from_utf8_lossy(&bytes).into_owned())
    } else {
        (
            "bytes",
            base64::engine::general_purpose::STANDARD.encode(&bytes),
        )
    };
    Answer::Value(Output::json(json!({
        "kind": kind,
        "content": content,
        "byteLength": byte_length,
        "exceededLimit": exceeded,
        "revision": revision,
    })))
}

pub async fn get_metadata(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(path)) = (
        input_string(&call, "workspaceId"),
        input_string(&call, "absolutePath"),
    ) else {
        return Answer::Original;
    };
    if workspace_root(&ctx, id).await.is_none() {
        return Answer::Original;
    }
    let Some(target) = normalize_absolute(&path) else {
        return Answer::Original;
    };
    let read = blocking(move || {
        let meta = match std::fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(None),
            Err(_) => return None,
        };
        let link = if meta.file_type().is_symlink() {
            std::fs::read_link(&target)
                .ok()
                .map(|t| t.to_string_lossy().into_owned())
        } else {
            None
        };
        let birth = node_path::birthtime_ms(&meta)?;
        Some(Some(json!({
            "absolutePath": target,
            "kind": kind_of(meta.file_type()),
            "size": meta.len(),
            "createdAt": node_path::iso_of_ms(birth),
            "modifiedAt": node_path::iso_of_ms(node_path::mtime_ms(&meta)),
            "accessedAt": node_path::iso_of_ms(node_path::atime_ms(&meta)),
            "mode": meta.mode(),
            "revision": node_path::revision(&meta),
            "symlinkTarget": link,
        })))
    })
    .await;
    match read {
        None => Answer::Original,
        Some(None) => Answer::Value(Output::json(Value::Null)),
        Some(Some(json)) => {
            let undefined_link = json["symlinkTarget"].is_null();
            let output = Output::json(json);
            Answer::Value(if undefined_link {
                output.with_undefined("symlinkTarget")
            } else {
                output
            })
        }
    }
}

/// `statPath` (a mutation that only reads): `~` against `HOME`, absolute as given, relative
/// against the workspace root. Any stat failure answers `null`.
pub async fn stat_path(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(path)) = (
        input_string(&call, "workspaceId"),
        input_string(&call, "path"),
    ) else {
        return Answer::Original;
    };
    let Some(root) = workspace_root(&ctx, id).await else {
        return Answer::Original;
    };
    let target = if let Some(rest) = path.strip_prefix('~') {
        match ctx.home.as_deref() {
            Some(home) => node_path::join(&[home, rest]),
            None => return Answer::Value(Output::json(Value::Null)),
        }
    } else if node_path::is_absolute(&path) {
        node_path::normalize(&path)
    } else {
        match node_path::resolve(&[&root, &path]) {
            Some(resolved) => resolved,
            None => return Answer::Original,
        }
    };
    let stat = blocking({
        let target = target.clone();
        move || Some(std::fs::metadata(&target).ok().map(|m| m.is_dir()))
    })
    .await;
    match stat {
        Some(Some(is_directory)) => Answer::Value(Output::json(json!({
            "resolvedPath": target,
            "isDirectory": is_directory,
        }))),
        Some(None) => Answer::Value(Output::json(Value::Null)),
        None => Answer::Original,
    }
}

/// `browseHost`: a directory anywhere on the host, hidden entries last, directories first.
pub async fn browse_host(ctx: Ctx, call: Call) -> Answer {
    let Some(home) = ctx.home.clone() else {
        return Answer::Original;
    };
    let Ok(input) = super::input::plain(&call) else {
        return Answer::Original;
    };
    // `z.object(...)`, not optional: no input is zod's refusal.
    let Some(input) = input else {
        return Answer::Original;
    };
    let Some(input) = input.as_object() else {
        return Answer::Original;
    };
    let include_hidden = match input.get("includeHidden") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Answer::Original,
    };
    let target = match input.get("path") {
        None => home.clone(),
        Some(Value::String(p)) if p.is_empty() => home.clone(),
        Some(Value::String(p)) => {
            let trimmed = js::trim(p);
            match trimmed.strip_prefix('~') {
                Some(rest)
                    if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') =>
                {
                    node_path::normalize(&node_path::join(&[&home, rest]))
                }
                _ if node_path::is_absolute(trimmed) => node_path::normalize(trimmed),
                _ => return Answer::Original,
            }
        }
        Some(_) => return Answer::Original,
    };
    let listed = blocking({
        let target = target.clone();
        move || {
            if !std::fs::metadata(&target).ok()?.is_dir() {
                return None;
            }
            let mut entries = Vec::new();
            for entry in std::fs::read_dir(&target).ok()? {
                let entry = entry.ok()?;
                let file_type = entry.file_type().ok()?;
                let name = entry.file_name().to_string_lossy().into_owned();
                entries.push((name, file_type.is_dir(), file_type.is_symlink()));
            }
            Some(entries)
        }
    })
    .await;
    let Some(mut entries) = listed else {
        return Answer::Original;
    };
    entries.retain(|(name, _, _)| include_hidden || !name.starts_with('.'));
    entries.sort_by(|a, b| {
        let (a_hidden, b_hidden) = (a.0.starts_with('.'), b.0.starts_with('.'));
        a_hidden
            .cmp(&b_hidden)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| js::locale_compare(&a.0, &b.0))
    });
    let parent = node_path::dirname(&target);
    let entries: Vec<Value> = entries
        .into_iter()
        .map(|(name, is_directory, is_symlink)| {
            json!({ "name": name, "isDirectory": is_directory, "isSymlink": is_symlink })
        })
        .collect();
    Answer::Value(Output::json(json!({
        "path": target,
        "parentPath": if parent == target { Value::Null } else { json!(parent) },
        "homePath": home,
        "entries": entries,
    })))
}

/// workspace-fs `DEFAULT_IGNORE_PATTERNS` (`**/<name>/**`), as the directory names they match,
/// plus `**/.claude/worktrees/**` and `**/*.tsbuildinfo`, checked in `search_index`.
const IGNORED_DIRS: [&str; 21] = [
    "node_modules",
    "dist",
    "build",
    "coverage",
    "target",
    "out",
    "vendor",
    ".git",
    ".next",
    ".turbo",
    ".cache",
    ".parcel-cache",
    ".vite",
    ".svelte-kit",
    ".vercel",
    ".venv",
    ".gradle",
    ".pnpm-store",
    ".yarn",
    ".worktrees",
    ".conductor",
];

/// workspace-fs `DEFAULT_IGNORE_DIR_NAMES`.
pub(crate) fn is_search_ignored_dir(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

const MAX_SEARCH_INDEX_ENTRIES: usize = 200_000;

/// One search-index file: (relative path with `/`, name).
pub(super) type IndexEntry = (String, String);

/// workspace-fs's search index (`buildSearchIndex`): every file under the root, symlinks left
/// out, ignored directories not entered, dot-named entries only with `includeHidden`.
/// `None` when the original's index would differ in a way not rebuilt here: a root that is not
/// a git repository (fast-glob's depth limit), or more files than the index holds.
pub(super) fn search_index(root: &str, include_hidden: bool) -> Option<Vec<IndexEntry>> {
    std::fs::metadata(format!("{root}/.git")).ok()?;
    let mut out = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(dir) = pending.pop() {
        let absolute = if dir.is_empty() {
            root.to_owned()
        } else {
            format!("{root}/{dir}")
        };
        let Ok(entries) = std::fs::read_dir(&absolute) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // The original turns `\` into `/` in every indexed path (`normalizePathForGlob`), so
            // `a\b.ts` becomes the file `b.ts` in folder `a`; leave such trees to it.
            if name.contains('\\') {
                return None;
            }
            if name.starts_with('.') && !include_hidden {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let relative = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            if kind.is_dir() {
                let claude_worktrees =
                    name == "worktrees" && (dir == ".claude" || dir.ends_with("/.claude"));
                if !IGNORED_DIRS.contains(&name.as_str()) && !claude_worktrees {
                    pending.push(relative);
                }
            } else if kind.is_file() && !name.ends_with(".tsbuildinfo") {
                out.push((relative, name));
                if out.len() > MAX_SEARCH_INDEX_ENTRIES {
                    return None;
                }
            }
        }
    }
    Some(out)
}

/// `pickFileReference` (workspace-fs `resolve-file-reference.ts`); returns the relative path.
fn pick_file_reference(
    files: &[IndexEntry],
    reference: &str,
    root: &str,
    preferred: &[String],
) -> Option<String> {
    let mut value = js::trim(reference).replace('\\', "/");
    let mut foreign = value.starts_with("~/");
    if node_path::is_absolute(&value) {
        let abs = node_path::normalize(&value);
        let root_norm = node_path::normalize(root);
        let root_norm = root_norm.trim_end_matches('/');
        let inside = abs == root_norm
            || abs
                .strip_prefix(root_norm)
                .is_some_and(|rest| rest.starts_with('/'));
        if inside {
            value = abs
                .strip_prefix(root_norm)
                .unwrap_or_default()
                .trim_start_matches('/')
                .to_owned();
        } else {
            foreign = true;
        }
    }
    let segments: Vec<&str> = value
        .split('/')
        .enumerate()
        .filter(|(i, s)| !s.is_empty() && !(*i == 0 && *s == "~"))
        .map(|(_, s)| s)
        .filter(|s| *s != "." && *s != "..")
        .collect();
    let name = *segments.last()?;
    let exact = segments.join("/");
    let mut best: Vec<&IndexEntry> = Vec::new();
    let mut best_shared = 0;
    for file in files {
        if file.1 != name {
            continue;
        }
        if !foreign && file.0 == exact {
            return Some(file.0.clone());
        }
        let parts: Vec<&str> = file.0.split('/').collect();
        let shared = segments
            .iter()
            .rev()
            .zip(parts.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        if foreign && shared < parts.len() {
            continue;
        }
        if shared > best_shared {
            best = vec![file];
            best_shared = shared;
        } else if shared == best_shared {
            best.push(file);
        }
    }
    if best.len() <= 1 {
        return best.first().map(|f| f.0.clone());
    }
    if let Some(found) = preferred.iter().find(|p| best.iter().any(|f| &f.0 == *p)) {
        return Some(found.clone());
    }
    best.sort_by(|a, b| {
        a.0.encode_utf16()
            .count()
            .cmp(&b.0.encode_utf16().count())
            .then_with(|| js::locale_compare(&a.0, &b.0))
    });
    best.first().map(|f| f.0.clone())
}

pub async fn resolve_file_reference(ctx: Ctx, call: Call) -> Answer {
    let (Some(id), Some(reference)) = (
        input_string(&call, "workspaceId"),
        input_string(&call, "reference"),
    ) else {
        return Answer::Original;
    };
    let Ok(input) = super::input::plain(&call) else {
        return Answer::Original;
    };
    let preferred: Vec<String> = match input.as_ref().and_then(|i| i.get("preferredRelativePaths"))
    {
        None => Vec::new(),
        Some(Value::Array(items)) => match items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect()
        {
            Some(list) => list,
            None => return Answer::Original,
        },
        Some(_) => return Answer::Original,
    };
    let Some(root) = workspace_root(&ctx, id).await else {
        return Answer::Original;
    };
    let Some(root) = normalize_absolute(&root) else {
        return Answer::Original;
    };
    let picked = blocking({
        let root = root.clone();
        move || {
            Some(
                search_index(&root, false)
                    .map(|files| pick_file_reference(&files, &reference, &root, &preferred)),
            )
        }
    })
    .await
    .flatten();
    match picked {
        None => Answer::Original,
        Some(None) => Answer::Value(Output::json(Value::Null)),
        Some(Some(relative)) => Answer::Value(Output::json(json!({
            "resolvedPath": node_path::normalize(&node_path::join(&[&root, &relative])),
        }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_absolute_paths_are_normalized_here() {
        assert_eq!(normalize_absolute("/a/./b/../c/").as_deref(), Some("/a/c"));
        assert_eq!(normalize_absolute("relative/x"), None);
    }

    #[test]
    fn picks_references_like_workspace_fs() {
        let files: Vec<IndexEntry> = [
            "src/index.ts",
            "lib/index.ts",
            "src/deep/util/index.ts",
            "packages/a/src/util.ts",
            "packages/b/src/util.ts",
        ]
        .iter()
        .map(|p| {
            (
                (*p).to_owned(),
                p.rsplit('/').next().unwrap_or(p).to_owned(),
            )
        })
        .collect();
        let pick = |r: &str, pref: &[&str]| {
            let pref: Vec<String> = pref.iter().map(|s| (*s).to_owned()).collect();
            pick_file_reference(&files, r, "/root", &pref)
        };
        assert_eq!(pick("src/index.ts", &[]).as_deref(), Some("src/index.ts"));
        assert_eq!(pick("index.ts", &[]).as_deref(), Some("lib/index.ts"));
        assert_eq!(
            pick("deep/util/index.ts", &[]).as_deref(),
            Some("src/deep/util/index.ts")
        );
        assert_eq!(
            pick("util.ts", &["packages/b/src/util.ts"]).as_deref(),
            Some("packages/b/src/util.ts")
        );
        assert_eq!(
            pick("/root/./src/index.ts", &[]).as_deref(),
            Some("src/index.ts")
        );
        assert_eq!(pick("missing.ts", &[]), None);
    }
}
