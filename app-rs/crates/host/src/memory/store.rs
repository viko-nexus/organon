//! What the memory review may change in the owner's memory files, by the rules of host-service's
//! store (`app/packages/host-service/src/memory/store.ts`, from Hermes Agent, MIT, Nous
//! Research). Both hosts write these files, so the lock and the format stay the same.

use std::io::{Error, ErrorKind, Result, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{ENTRY_DELIMITER, entries, scan_for_threats};
use crate::js;

const GLOBAL_LIMIT: usize = 1_375;
const PROJECT_LIMIT: usize = 2_200;
/// A lock this old was left by a writer that crashed.
const LOCK_STALE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Scope<'a> {
    Global,
    Project(&'a str),
}

impl Scope<'_> {
    fn limit(self) -> usize {
        match self {
            Self::Global => GLOBAL_LIMIT,
            Self::Project(_) => PROJECT_LIMIT,
        }
    }

    fn is(self, stored: &Value) -> bool {
        match self {
            Self::Global => stored["kind"] == "global",
            Self::Project(id) => stored["kind"] == "project" && stored["projectId"] == id,
        }
    }
}

pub(super) struct Store(PathBuf);

impl Store {
    pub(super) fn new(app_home: &Path) -> Self {
        Self(app_home.join("memory"))
    }

    fn path(&self, scope: Scope<'_>) -> Result<PathBuf> {
        Ok(match scope {
            Scope::Global => self.0.join("global.md"),
            Scope::Project(id) => {
                let valid = (1..=128).contains(&id.len())
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
                if !valid {
                    return Err(Error::other("Invalid project id"));
                }
                self.0.join("projects").join(format!("{id}.md"))
            }
        })
    }

    pub(super) fn entries(&self, scope: Scope<'_>) -> Result<Vec<String>> {
        entries(&self.path(scope)?)
    }

    fn list(&self, name: &str) -> Vec<Value> {
        std::fs::read(self.0.join(name))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    /// The texts the owner turned down: `add`, not to be added again, or `remove`, to be kept.
    pub(super) fn dismissed(&self, action: &str) -> Vec<String> {
        self.list("dismissed.json")
            .iter()
            .filter(|item| item["action"] == action)
            .filter_map(|item| item["text"].as_str().map(str::to_owned))
            .collect()
    }

    /// Whether a change that waits for the owner, from before D-101, is about the same entry.
    pub(super) fn waits(&self, scope: Scope<'_>, old: Option<&str>, new: Option<&str>) -> bool {
        self.list("pending.json").iter().any(|change| {
            let text = |key: &str| change[key].as_str();
            scope.is(&change["scope"])
                && (new.is_some_and(|new| text("newText").map(js::trim) == Some(js::trim(new)))
                    || old.is_some() && text("oldText") == old)
        })
    }

    /// Adds `new`, removes the entry `old`, or puts `new` in its place. False when the safety gate,
    /// the owner's earlier answer, the size limit or the entries themselves refuse it.
    pub(super) fn change(
        &self,
        scope: Scope<'_>,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<bool> {
        let new = new.map(js::trim);
        if let Some(new) = new
            && (new.is_empty()
                || new.contains(ENTRY_DELIMITER)
                || !scan_for_threats(new).is_empty()
                || self.dismissed("add").iter().any(|text| text == new))
        {
            return Ok(false);
        }
        if let Some(old) = old
            && self
                .dismissed("remove")
                .iter()
                .any(|text| text == js::trim(old))
        {
            return Ok(false);
        }
        let path = self.path(scope)?;
        make_private_dir(&self.0.join("projects"))?;
        let _lock = Lock::take(&path)?;
        let mut kept = entries(&path)?;
        if new.is_some_and(|new| kept.iter().any(|entry| entry == new)) {
            return Ok(false);
        }
        let at = match old {
            None => kept.len(),
            Some(old) => match kept.iter().position(|entry| entry == old) {
                Some(at) => {
                    kept.remove(at);
                    at
                }
                None => return Ok(false),
            },
        };
        if let Some(new) = new {
            kept.insert(at, new.to_owned());
        }
        let text = kept.join(ENTRY_DELIMITER);
        if new.is_some() && text.encode_utf16().count() > scope.limit() {
            return Ok(false);
        }
        write_private(&path, text.as_bytes())?;
        Ok(true)
    }
}

/// host-service's lock: a file beside the target. A held one fails the write, a few KB, at once.
struct Lock(PathBuf);

impl Lock {
    fn take(path: &Path) -> Result<Self> {
        let mut lock = path.as_os_str().to_owned();
        lock.push(".lock");
        let lock = PathBuf::from(lock);
        let create = || std::fs::File::create_new(&lock).map(|_| ());
        if let Err(error) = create() {
            if error.kind() != ErrorKind::AlreadyExists {
                return Err(error);
            }
            let age = std::fs::metadata(&lock)?.modified()?.elapsed();
            if age.is_ok_and(|age| age > LOCK_STALE) {
                let _ = std::fs::remove_file(&lock);
                create()?;
            } else {
                return Err(Error::other("Memory file is busy"));
            }
        }
        Ok(Self(lock))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn make_private_dir(dir: &Path) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

/// Replaces a file only its owner may read, in one step.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::other("Missing memory directory"))?;
    make_private_dir(parent)?;
    let id = js::random_uuid().ok_or_else(|| Error::other("Could not mint temporary name"))?;
    let temporary = parent.join(format!(".memory-{id}"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
