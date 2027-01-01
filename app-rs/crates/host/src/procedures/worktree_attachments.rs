//! `attachments.writeIntoWorktree` (phase 29-2, from desktop main's attachments router): files
//! dropped or pasted into a local workspace, written into its `.organon/attachments` for the
//! agent. A `path` item names a file on this machine, so a relayed caller is refused.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{Value, json};

use super::{Answer, Caller};
use crate::trpc::{Call, Output, procedure_error};

/// `WORKSPACE_ATTACHMENTS_DIR` (shared/workspace-attachments.ts).
const ATTACHMENTS_DIR: &str = ".organon/attachments";
const GITIGNORE: &str = "*\n";
/// `MAX_ATTACHMENTS` and `MAX_ATTACHMENT_BYTES` (shared/attachment-limits.ts).
const MAX_ATTACHMENTS: usize = 10;
const MAX_BASE64_LEN: usize = (200 * 1024 * 1024usize).div_ceil(3) * 4;
const MAX_NAME_ATTEMPTS: usize = 50;
const RELAYED: &str = "Files are only written into a worktree for callers on this machine.";

#[derive(Debug)]
pub(super) enum Item {
    Path(String),
    Base64 { name: String, data: String },
}

/// The zod schema: a worktree path and 1 to 10 items; `None` is a BAD_REQUEST.
fn parse(call: &Call) -> Option<(String, Vec<Item>)> {
    let input = super::input::object(call)?;
    let worktree = input.get("worktreePath")?.as_str()?;
    let items = input.get("items")?.as_array()?;
    if worktree.is_empty() || items.is_empty() || items.len() > MAX_ATTACHMENTS {
        return None;
    }
    let text = |item: &Value, key: &str| item.get(key)?.as_str().map(str::to_owned);
    let items = items
        .iter()
        .map(|item| match item.get("kind")?.as_str()? {
            "path" => text(item, "sourcePath")
                .filter(|p| !p.is_empty())
                .map(Item::Path),
            "base64" => {
                let data = text(item, "data").filter(|d| d.len() <= MAX_BASE64_LEN)?;
                Some(Item::Base64 {
                    name: text(item, "name")?,
                    data,
                })
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((worktree.to_owned(), items))
}

pub(super) enum Fail {
    BadRequest(String),
    Io(std::io::Error),
}

impl From<std::io::Error> for Fail {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// `assertLocalAbsolute`: a UNC path (`//server/share`) would open an SMB connection, which can
/// leak the user's NTLM hash on Windows.
fn assert_local_absolute(path: &str) -> Result<(), Fail> {
    if !path.starts_with('/') || path.starts_with("//") || path.starts_with("/\\") {
        return Err(Fail::BadRequest(format!(
            "Not a local absolute path: {path}"
        )));
    }
    Ok(())
}

/// `sanitizeAttachmentFileName`.
fn sanitize(raw: &str) -> Option<String> {
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    (!sanitized.is_empty() && sanitized != "." && sanitized != "..").then_some(sanitized)
}

/// `attachmentNameWithSuffix`: the base, then `stem_n.ext`; a leading dot is no extension.
fn with_suffix(base: &str, attempt: usize) -> String {
    if attempt == 0 {
        return base.to_owned();
    }
    match base.rfind('.') {
        Some(dot) if dot > 0 => format!("{}_{attempt}{}", &base[..dot], &base[dot..]),
        _ => format!("{base}_{attempt}"),
    }
}

fn base_name(item: &Item, index: usize) -> String {
    let raw = match item {
        Item::Path(source) => Path::new(source)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        Item::Base64 { name, .. } => name.clone(),
    };
    sanitize(&raw).unwrap_or_else(|| format!("attachment_{}", index + 1))
}

fn source_problem(source: &str) -> Result<Option<&'static str>, Fail> {
    let checked = std::fs::metadata(source).and_then(|meta| {
        if !meta.is_file() {
            return Ok(Some("not-a-file"));
        }
        std::fs::File::open(source).map(|_| None)
    });
    match checked {
        Ok(problem) => Ok(problem),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(Some("missing"))
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Ok(Some("unreadable")),
        Err(e) => Err(e.into()),
    }
}

/// `ensureWorkspaceAttachmentsDir`: the `.gitignore` is create-only, so a user's edit wins. A
/// symlinked `.organon` or `attachments` is refused: the files would land outside the worktree.
fn ensure_dir(worktree: &str) -> Result<PathBuf, Fail> {
    let mut dir = PathBuf::from(worktree);
    for part in ATTACHMENTS_DIR.split('/') {
        dir.push(part);
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(Fail::BadRequest(format!(
                    "Not a folder in the worktree: {}",
                    dir.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    std::fs::create_dir_all(&dir)?;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(".gitignore"))
    {
        Ok(mut file) => std::io::Write::write_all(&mut file, GITIGNORE.as_bytes())?,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(dir)
}

/// Create-only, so an earlier attachment is never overwritten. A copy, not a clone: a clone of
/// a watched file reads as a change on macOS.
fn write_exclusive(item: &Item, bytes: Option<&[u8]>, destination: &Path) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    match (item, bytes) {
        (_, Some(bytes)) => std::io::Write::write_all(&mut file, bytes),
        (Item::Path(source), None) => {
            std::io::copy(&mut std::fs::File::open(source)?, &mut file).map(|_| ())
        }
        (Item::Base64 { .. }, None) => Ok(()),
    }
}

pub(super) fn write(worktree: &str, items: &[Item]) -> Result<Value, Fail> {
    assert_local_absolute(worktree)?;
    if !std::fs::metadata(worktree)?.is_dir() {
        return Err(Fail::BadRequest(format!("Not a directory: {worktree}")));
    }
    for (index, item) in items.iter().enumerate() {
        let Item::Path(source) = item else { continue };
        assert_local_absolute(source)?;
        if let Some(problem) = source_problem(source)? {
            return Ok(json!({ "ok": false, "index": index, "problem": problem }));
        }
    }
    let decoded = items
        .iter()
        .map(|item| match item {
            Item::Base64 { data, .. } => base64::engine::general_purpose::STANDARD
                .decode(data)
                .map(Some)
                .map_err(|_| Fail::BadRequest("Attachment data is not base64".into())),
            Item::Path(_) => Ok(None),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let dir = ensure_dir(worktree)?;
    let mut paths = Vec::new();
    for (index, (item, bytes)) in items.iter().zip(&decoded).enumerate() {
        let base = base_name(item, index);
        let mut written = None;
        for attempt in 0..MAX_NAME_ATTEMPTS {
            let name = with_suffix(&base, attempt);
            match write_exclusive(item, bytes.as_deref(), &dir.join(&name)) {
                Ok(()) => {
                    written = Some(name);
                    break;
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        let Some(name) = written else {
            return Err(Fail::Io(std::io::Error::other(format!(
                "Could not find a free name for {base}"
            ))));
        };
        paths.push(format!("{ATTACHMENTS_DIR}/{name}"));
    }
    Ok(json!({ "ok": true, "paths": paths }))
}

pub async fn write_into_worktree(call: Call, caller: Caller) -> Answer {
    let error = |code: &str, message: &str| {
        let (shape, meta) = procedure_error(code, message, &call.path);
        Answer::Error(shape, meta)
    };
    if caller.relayed {
        return error("FORBIDDEN", RELAYED);
    }
    let Some((worktree, items)) = parse(&call) else {
        return Answer::Refused;
    };
    let written = tokio::task::spawn_blocking(move || write(&worktree, &items)).await;
    match written {
        Ok(Ok(value)) => Answer::Value(Output::json(value)),
        Ok(Err(Fail::BadRequest(message))) => error("BAD_REQUEST", &message),
        Ok(Err(Fail::Io(e))) => error("INTERNAL_SERVER_ERROR", &e.to_string()),
        Err(_) => error("INTERNAL_SERVER_ERROR", "Internal server error"),
    }
}

#[cfg(test)]
mod tests;
