//! `attachments.upload`, `read` and `delete` (trpc/router/attachments/attachments.ts and
//! storage.ts): the per-org store under `HOST_MANIFEST_DIR/attachments`, one folder per
//! attachment with its bytes and a `metadata.json`.
//!
//! Every error goes to the original, so its messages reach the client; each check it makes
//! before writing is made here first. The daily sweep stays with the original
//! (`importFromCloud` was removed on 2026-12-22, D-112).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::sync::LazyLock;

use base64::Engine;
use serde_json::{Map, Value, json};

use super::filesystem::blocking;
use super::{Answer, Ctx};
use crate::js;
use crate::node_path;
use crate::trpc::{Call, Output};

/// `MAX_INLINE_ATTACHMENT_BYTES` (shared/attachment-limits.ts).
const MAX_INLINE_BYTES: u64 = 25 * 1024 * 1024;

const FALLBACK_MEDIA_TYPE: &str = "application/octet-stream";

/// `FILE_ID_INDEX_DIR`.
const FILE_ID_INDEX_DIR: &str = ".by-file-id";

/// mime-types' first extension of each media type, from the version host-service runs
/// (scripts/mime-extensions.ts).
static EXTENSIONS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!("mime_extensions.json"))
        .ok()
        .and_then(|table| {
            let map = table.get("extensions")?.as_object()?;
            Some(
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect(),
            )
        })
        .unwrap_or_default()
});

/// `mimeTypes.extension(type)`: `Some(None)` when it has none, `None` when the answer is the
/// original's to give. JavaScript's `\s` and `toLowerCase` take more than ASCII, so a type
/// that is not ASCII is handed back.
fn extension(media_type: &str) -> Option<Option<String>> {
    if !media_type.is_ascii() {
        return None;
    }
    let space = |c: char| matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ');
    let token = media_type
        .trim_start_matches(space)
        .split(|c| c == ';' || space(c))
        .next()
        .unwrap_or_default();
    Some(EXTENSIONS.get(&token.to_ascii_lowercase()).cloned())
}

/// `getAttachmentsRoot()`: `HOST_MANIFEST_DIR` or the app folder's `host/standalone`, then
/// `attachments`. A relative one would resolve against the original's working folder.
pub(crate) fn root(ctx: &Ctx) -> Option<String> {
    if ctx.paths_not_unicode {
        return None;
    }
    let base = ctx
        .host_manifest_dir()
        .or_else(|| Some(node_path::join(&[&ctx.app_home()?, "host", "standalone"])))?;
    let root = node_path::join(&[&base, "attachments"]);
    node_path::is_absolute(&root).then_some(root)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `writeFileSync(path, data, { mode: 0o600 })`.
fn write_private(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)
}

/// `writeFileSync` over an existing file, as a rename: the original reads `metadata.json` from
/// its own process and must never see it half written. The file keeps its mode, as an overwrite
/// would. A symlink or a file with other links is written through by the original, so it is
/// handed back.
fn replace_file(path: &str, bytes: &[u8]) -> Option<()> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.nlink() != 1 {
        return None;
    }
    let temp = format!("{path}.organon-tmp-{}", js::random_uuid()?);
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut f| f.write_all(bytes))
        .and_then(|()| std::fs::set_permissions(&temp, meta.permissions()))
        .and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    Some(())
}

/// `rmSync(path, { recursive: true, force: true })`: a symlink or file is unlinked, a folder
/// removed with what it holds, a missing path is fine.
fn remove_all(path: &str) -> Option<()> {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    };
    match removed {
        Ok(()) => Some(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(()),
        Err(_) => None,
    }
}

fn uuid_input(call: &Call) -> Option<String> {
    let input = super::input::object(call)?;
    let id = input.get("attachmentId")?.as_str()?;
    super::config::is_uuid(id).then(|| id.to_owned())
}

/// What `readAttachmentMetadata` returns, as far as Rust can tell it.
enum Stored {
    /// No metadata file, or one `JSON.parse` refuses too: `null`.
    Missing,
    Found(Value),
}

/// `readAttachmentMetadata`, or `None` when `JSON.parse` might read the file differently
/// (bytes that are not UTF-8, escapes and numbers serde refuses).
fn read_metadata(root: &str, id: &str) -> Option<Stored> {
    let path = node_path::join(&[root, id, "metadata.json"]);
    // `existsSync` follows symlinks and turns every error into `false`.
    if std::fs::metadata(&path).is_err() {
        return Some(Stored::Missing);
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return Some(Stored::Missing),
    };
    let text = String::from_utf8(bytes).ok()?;
    serde_json::from_str(&text).ok().map(Stored::Found)
}

/// A JavaScript value's truthiness.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn has_proto_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| k == "__proto__" || has_proto_key(v)),
        Value::Array(items) => items.iter().any(has_proto_key),
        _ => false,
    }
}

// ── upload ───────────────────────────────────────────────────────────

struct Upload {
    bytes: Vec<u8>,
    declared: String,
    original_filename: Option<String>,
}

/// The input as zod and the size checks take it, or `None` for the original's answer.
fn upload_input(call: &Call) -> Option<Upload> {
    let input = super::input::object(call)?;
    let data = input.get("data")?.as_object()?;
    if data.get("kind")? != "base64" {
        return None;
    }
    let encoded = data.get("data")?.as_str()?;
    // `estimateDecodedBase64Bytes`, before anything is decoded.
    let padding = if encoded.ends_with("==") {
        2
    } else {
        usize::from(encoded.ends_with('='))
    };
    let estimate = (encoded.len() * 3 / 4).saturating_sub(padding);
    if encoded.is_empty() || estimate as u64 > MAX_INLINE_BYTES {
        return None;
    }
    // Node decodes loose base64 its own way; canonical base64 decodes the same everywhere.
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    if bytes.is_empty() || base64::engine::general_purpose::STANDARD.encode(&bytes) != encoded {
        return None;
    }
    let declared = input.get("mediaType")?.as_str()?.to_owned();
    let original_filename = match input.get("originalFilename") {
        None => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => return None,
    };
    Some(Upload {
        bytes,
        declared,
        original_filename,
    })
}

/// `writeAttachment`: the folder, the bytes, then the metadata. A failure removes the new
/// folder again, so nothing is left for the original's own try.
fn store(root: &str, upload: Upload) -> Option<Value> {
    // `mediaTypeOf`: a type mime-types cannot name a file for becomes the generic binary.
    let (media_type, ext) = match extension(&upload.declared)? {
        Some(ext) => (upload.declared, ext),
        None => (
            FALLBACK_MEDIA_TYPE.to_owned(),
            extension(FALLBACK_MEDIA_TYPE)??,
        ),
    };
    let id = js::random_uuid()?;
    let dir = node_path::join(&[root, &id]);
    let now = now_ms();
    let size = upload.bytes.len();
    let mut metadata = Map::new();
    metadata.insert("attachmentId".into(), json!(id));
    metadata.insert("mediaType".into(), json!(media_type));
    if let Some(name) = &upload.original_filename {
        metadata.insert("originalFilename".into(), json!(name));
    }
    metadata.insert("sizeBytes".into(), json!(size));
    metadata.insert("createdAt".into(), json!(now));
    metadata.insert("lastUsedAt".into(), json!(now));
    let text = js::stringify_pretty(&Value::Object(metadata));

    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    let written = write_private(
        &node_path::join(&[&dir, &format!("{id}.{ext}")]),
        &upload.bytes,
    )
    .and_then(|()| write_private(&node_path::join(&[&dir, "metadata.json"]), text.as_bytes()));
    if written.is_err() {
        let _ = remove_all(&dir);
        return None;
    }
    Some(json!({
        "attachmentId": id,
        "originalFilename": upload.original_filename,
        "mediaType": media_type,
        "sizeBytes": size,
    }))
}

pub async fn upload(ctx: Ctx, call: Call) -> Answer {
    let Some(root) = root(&ctx) else {
        return Answer::Original;
    };
    // Up to 25 MiB of base64 is decoded and checked: off the async threads.
    match blocking(move || store(&root, upload_input(&call)?)).await {
        None => Answer::Original,
        Some(json) => {
            let no_name = json["originalFilename"].is_null();
            let output = Output::json(json);
            Answer::Value(if no_name {
                output.with_undefined("originalFilename")
            } else {
                output
            })
        }
    }
}

/// An attachment as a chat's agent gets it.
pub(crate) struct ForAgent {
    pub(crate) path: String,
    pub(crate) media_type: String,
    /// Base64, for images only.
    pub(crate) image: Option<String>,
}

/// `createAttachmentResolver` for an entry of this host's store: its path, and an image's bytes.
/// `hand_out` stamps it as used, so the daily sweep keeps it.
pub(crate) async fn for_agent(root: String, id: String) -> Option<ForAgent> {
    if !super::config::is_uuid(&id) {
        return None;
    }
    blocking(move || {
        let handed = hand_out(&root, &id)?;
        let media_type = handed["mediaType"].as_str()?.to_owned();
        let ext = extension(&media_type)??;
        Some(ForAgent {
            path: node_path::join(&[&root, &id, &format!("{id}.{ext}")]),
            image: media_type
                .starts_with("image/")
                .then(|| handed["data"].as_str().map(str::to_owned))
                .flatten(),
            media_type,
        })
    })
    .await
}

/// An attachment as a terminal agent's prompt names it.
pub(crate) enum PathHandOut {
    Found {
        path: String,
        name: Option<String>,
    },
    /// `resolveAttachmentPath` returned `null`.
    Missing,
}

/// `handOutAttachment` for a terminal launch: the file's path and its original name, with the
/// metadata stamped as used. `None` when the answer is the original's to give, as for a media
/// type it would refuse with an error.
pub(crate) fn hand_out_path(root: &str, id: &str) -> Option<PathHandOut> {
    let metadata = match read_metadata(root, id)? {
        Stored::Missing | Stored::Found(Value::Null) => return Some(PathHandOut::Missing),
        Stored::Found(Value::Object(metadata)) => metadata,
        Stored::Found(_) => return None,
    };
    if has_proto_key(&Value::Object(metadata.clone())) {
        return None;
    }
    let ext = extension(metadata.get("mediaType")?.as_str()?)??;
    let name = match metadata.get("originalFilename") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => return None,
    };
    let path = node_path::join(&[root, id, &format!("{id}.{ext}")]);
    if std::fs::metadata(&path).is_err() {
        return Some(PathHandOut::Missing);
    }
    let file = node_path::join(&[root, id, "metadata.json"]);
    replace_file(&file, stamp(metadata, now_ms()).as_bytes())?;
    Some(PathHandOut::Found { path, name })
}

// ── read ─────────────────────────────────────────────────────────────

/// `handOutAttachment` and the read after it: the metadata stamped with `lastUsedAt`, then the
/// bytes as base64. Each check that ends in the original's error comes before the stamp.
fn hand_out(root: &str, id: &str) -> Option<Value> {
    let Stored::Found(Value::Object(metadata)) = read_metadata(root, id)? else {
        return None;
    };
    if has_proto_key(&Value::Object(metadata.clone())) {
        return None;
    }
    let media_type = metadata.get("mediaType")?.as_str()?.to_owned();
    let ext = extension(&media_type)??;
    // The original stamps the metadata, then refuses an attachment over the limit.
    let size = metadata.get("sizeBytes")?.as_f64()?;
    if size > MAX_INLINE_BYTES as f64 {
        return None;
    }
    // `existsSync`, then bytes Rust can hand out: a regular file within the limit. A device or a
    // larger file is the original's to read or refuse. The bytes are read before the stamp, so a
    // failure leaves nothing changed.
    let file = node_path::join(&[root, id, &format!("{id}.{ext}")]);
    let found = std::fs::metadata(&file).ok()?;
    if !found.is_file() || found.len() > MAX_INLINE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&file)
        .ok()?
        .take(MAX_INLINE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_INLINE_BYTES {
        return None;
    }
    let path = node_path::join(&[root, id, "metadata.json"]);
    replace_file(&path, stamp(metadata, now_ms()).as_bytes())?;
    Some(json!({
        "mediaType": media_type,
        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// `JSON.stringify({ ...metadata, lastUsedAt: now }, null, 2)`: a key it had keeps its place.
fn stamp(mut metadata: Map<String, Value>, now: u64) -> String {
    metadata.insert("lastUsedAt".into(), json!(now));
    js::stringify_pretty(&Value::Object(metadata))
}

pub async fn read(ctx: Ctx, call: Call) -> Answer {
    let (Some(root), Some(id)) = (root(&ctx), uuid_input(&call)) else {
        return Answer::Original;
    };
    blocking(move || hand_out(&root, &id))
        .await
        .map_or(Answer::Original, |v| Answer::Value(Output::json(v)))
}

// ── delete ───────────────────────────────────────────────────────────

/// `deleteAttachment`: its file-id index entry if it still names this attachment, then its
/// folder.
fn remove(root: &str, id: &str) -> Option<Value> {
    if let Stored::Found(metadata) = read_metadata(root, id)?
        && truthy(&metadata)
    {
        // `unindexAttachmentFileId`: only a string joins into a path; another truthy value
        // makes the original throw.
        match metadata.get("fileId") {
            Some(file_id) if truthy(file_id) => {
                let file_id = file_id.as_str()?;
                // `readFileSync(_, "utf-8") === metadata.attachmentId`: the id the metadata
                // names, not the one asked for (a folder reached through a symlink names its
                // target). Missing, it equals nothing; `null` would equal a failed read.
                let named = match metadata.get("attachmentId") {
                    None => None,
                    Some(Value::String(named)) => Some(named.as_str()),
                    Some(_) => return None,
                };
                let index = node_path::join(&[root, FILE_ID_INDEX_DIR, file_id]);
                if let Some(named) = named
                    && std::fs::read(&index).is_ok_and(|b| String::from_utf8_lossy(&b) == named)
                {
                    std::fs::remove_file(&index).ok()?;
                }
            }
            _ => {}
        }
    }
    remove_all(&node_path::join(&[root, id]))?;
    Some(json!({ "success": true }))
}

pub async fn delete(ctx: Ctx, call: Call) -> Answer {
    let (Some(root), Some(id)) = (root(&ctx), uuid_input(&call)) else {
        return Answer::Original;
    };
    blocking(move || remove(&root, &id))
        .await
        .map_or(Answer::Original, |v| Answer::Value(Output::json(v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_follow_mime_types() -> Result<(), String> {
        let table: Value = serde_json::from_str(include_str!("mime_extensions.json"))
            .map_err(|e| e.to_string())?;
        let checks = table["checks"].as_array().ok_or("checks")?;
        for check in checks {
            let input = check["input"].as_str().ok_or("input")?;
            let expected = check["extension"].as_str().map(str::to_owned);
            match extension(input) {
                Some(found) => assert_eq!(found, expected, "{input:?}"),
                None => assert!(!input.is_ascii(), "{input:?} handed back"),
            }
        }
        assert!(EXTENSIONS.len() > 1000);
        assert_eq!(extension("image/jpeg"), Some(Some("jpg".to_owned())));
        Ok(())
    }

    /// Expected values printed by Organon's Electron 44 run as Node.
    #[test]
    fn a_stamp_keeps_javascripts_key_order_and_numbers() -> Result<(), String> {
        let parse = |s: &str| match serde_json::from_str::<Value>(s) {
            Ok(Value::Object(map)) => Ok(map),
            other => Err(format!("{other:?}")),
        };
        let odd = parse(
            r#"{"b": 1, "2": "two", "mediaType": "image/png", "x": {"9": [1.0, 1e21, -0, 0.000001]}, "name": "q\"\u2028\u001f"}"#,
        )?;
        assert_eq!(
            stamp(odd, 1_795_454_189_636),
            "{\n  \"2\": \"two\",\n  \"b\": 1,\n  \"mediaType\": \"image/png\",\n  \"x\": {\n    \"9\": [\n      1,\n      1e+21,\n      0,\n      0.000001\n    ]\n  },\n  \"name\": \"q\\\"\u{2028}\\u001f\",\n  \"lastUsedAt\": 1795454189636\n}"
        );
        let stamped = parse(r#"{"lastUsedAt": 5, "a": 1, "10": 2}"#)?;
        assert_eq!(
            stamp(stamped, 7),
            "{\n  \"10\": 2,\n  \"lastUsedAt\": 7,\n  \"a\": 1\n}"
        );
        Ok(())
    }

    #[test]
    fn a_read_stamps_by_rename_and_leaves_devices_alone() -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let root = dir.path().to_string_lossy().into_owned();
        let id = "a1a1a1a1-0000-4000-8000-000000000001";
        let folder = dir.path().join(id);
        std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let metadata = folder.join("metadata.json");
        let before = r#"{"mediaType": "image/png", "sizeBytes": 3}"#;
        std::fs::write(&metadata, before).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&metadata, std::fs::Permissions::from_mode(0o644))
            .map_err(|e| e.to_string())?;

        // Bytes that never end: the original's to refuse, and nothing is stamped.
        let bytes = folder.join(format!("{id}.png"));
        std::os::unix::fs::symlink("/dev/zero", &bytes).map_err(|e| e.to_string())?;
        assert!(hand_out(&root, id).is_none());
        assert_eq!(
            std::fs::read_to_string(&metadata).map_err(|e| e.to_string())?,
            before
        );

        // A plain file: read, then the metadata replaced with its mode kept.
        std::fs::remove_file(&bytes).map_err(|e| e.to_string())?;
        std::fs::write(&bytes, "PNG").map_err(|e| e.to_string())?;
        let answer = hand_out(&root, id).ok_or("no answer")?;
        assert_eq!(answer, json!({ "mediaType": "image/png", "data": "UE5H" }));
        let stamped = std::fs::read_to_string(&metadata).map_err(|e| e.to_string())?;
        assert!(stamped.contains("\"lastUsedAt\": "));
        let mode = std::fs::metadata(&metadata).map_err(|e| e.to_string())?;
        assert_eq!(mode.permissions().mode() & 0o777, 0o644);
        let left = std::fs::read_dir(&folder)
            .map_err(|e| e.to_string())?
            .count();
        assert_eq!(left, 2, "no temporary file left");

        // Metadata reached through a symlink is the original's to write through.
        let real = dir.path().join("real.json");
        std::fs::rename(&metadata, &real).map_err(|e| e.to_string())?;
        std::os::unix::fs::symlink(&real, &metadata).map_err(|e| e.to_string())?;
        assert!(hand_out(&root, id).is_none());
        Ok(())
    }

    #[test]
    fn truthiness_is_javascripts() {
        for falsy in [json!(null), json!(false), json!(0), json!(-0.0), json!("")] {
            assert!(!truthy(&falsy), "{falsy}");
        }
        for value in [json!(true), json!(1), json!("0"), json!([]), json!({})] {
            assert!(truthy(&value), "{value}");
        }
    }

    #[test]
    fn a_failed_upload_leaves_no_folder() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let root = dir.path().join("attachments");
        // A file where the store's root folder belongs: nothing can be created under it.
        std::fs::write(&root, "x").map_err(|e| e.to_string())?;
        let upload = Upload {
            bytes: b"hi".to_vec(),
            declared: "text/plain".into(),
            original_filename: None,
        };
        assert!(store(&root.to_string_lossy(), upload).is_none());
        assert_eq!(std::fs::read(&root).map_err(|e| e.to_string())?, b"x");
        Ok(())
    }
}
