//! An agent's own skills (phase 19 step 9), by OpenBot's rules: folders with a `SKILL.md`
//! ([Agent Skills](https://agentskills.io/specification)), at most 32 installed, and a copy that
//! was changed by hand is never replaced or removed without a yes.
//!
//! They live in `~/.organon/agents/<id>/`, never in a project (D-83): `skills/` is what the agent
//! sees, `skills-disabled/` what is switched off, and `skills-lock.json` the hashes of what was
//! installed. A folder that is not in the lock was put there by the owner or the agent.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::agent_profiles::{self, Outcome};
use super::skill_library::Library;
use super::{Answer, Ctx};
use crate::js;
use crate::trpc::Call;

// OpenBot's limits (input-limits.ts `agentSkills`, skill-package.ts).
const LIMIT: usize = 32;
const DESCRIPTION_MAX: usize = 1_024;
const FILES_MAX: usize = 200;
const BYTES_MAX: u64 = 10 * 1024 * 1024;
/// What the list in the instructions shows of a description.
const SHORT_DESCRIPTION: usize = 200;

pub(super) const SKILL_FILE: &str = "SKILL.md";
const LOCK_FILE: &str = "skills-lock.json";
/// The plugin Claude Code loads an agent's skills as, so it lists them as `agent:<name>`.
const PLUGIN: &str = "agent";

/// One change at a time, in any agent's folder.
pub(super) static CHANGING: Mutex<()> = Mutex::new(());

/// A tRPC error code and what the person reads.
pub(super) type Refusal = (&'static str, String);
pub(super) type R<T> = Result<T, Refusal>;

pub(super) fn failed(doing: &str, path: &Path, error: &std::io::Error) -> Refusal {
    (
        "INTERNAL_SERVER_ERROR",
        format!("Could not {doing} {}: {error}", path.display()),
    )
}

/// A skill's name is its folder's name: lowercase letters, digits and single hyphens.
pub(super) fn is_name(name: &str) -> bool {
    name.len() <= 64
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[derive(Deserialize)]
pub(super) struct Front {
    pub(super) name: String,
    pub(super) description: String,
}

/// The block at the top of a `SKILL.md`, and what comes after it.
pub(super) fn split(text: &str) -> Result<(&str, &str), &'static str> {
    const MISSING: &str = "SKILL.md must start with a block between --- lines.";
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (first, rest) = text.split_once('\n').ok_or(MISSING)?;
    if first.trim_end() != "---" {
        return Err(MISSING);
    }
    let mut end = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Ok((&rest[..end], &rest[end + line.len()..]));
        }
        end += line.len();
    }
    Err(MISSING)
}

/// The name and description a `SKILL.md` gives, or what is wrong with it.
pub(super) fn front(text: &str) -> Result<Front, &'static str> {
    let (block, _) = split(text)?;
    let front: Front = serde_saphyr::from_str(block).map_err(|_| {
        "The block at the top of SKILL.md must be YAML with a name and a description. Put quotes around a text with a colon or brackets."
    })?;
    if !is_name(&front.name) {
        return Err(
            "The skill's name may have lowercase letters, digits and single hyphens, up to 64 characters.",
        );
    }
    let description = js::trim(&front.description);
    if description.is_empty() || description.encode_utf16().count() > DESCRIPTION_MAX {
        return Err("The skill's description must have 1 to 1,024 characters.");
    }
    Ok(Front {
        description: description.to_owned(),
        name: front.name,
    })
}

/// The skill in `folder`, whose name must be `slug`.
pub(super) fn read_front(folder: &Path, slug: &str) -> Result<Front, &'static str> {
    const UNREADABLE: &str = "This folder has no SKILL.md that can be read.";
    let file = folder.join(SKILL_FILE);
    // The folder can be the agent's own, and a pipe or a device would never end.
    let meta = std::fs::metadata(&file).map_err(|_| UNREADABLE)?;
    if !meta.is_file() || meta.len() > BYTES_MAX {
        return Err(UNREADABLE);
    }
    let text = std::fs::read_to_string(&file).map_err(|_| UNREADABLE)?;
    let front = front(&text)?;
    if front.name != slug {
        return Err("The name in SKILL.md is not the folder's name.");
    }
    Ok(front)
}

#[derive(PartialEq)]
pub(super) struct File {
    pub(super) bytes: Vec<u8>,
    pub(super) executable: bool,
}

pub(super) type Files = BTreeMap<String, File>;

/// What tools and the Finder leave behind, which is no part of a skill.
fn is_leftover(name: &str) -> bool {
    matches!(
        name,
        ".DS_Store"
            | "node_modules"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
    )
}

/// Every file under `root` by its relative path. Links are refused, since they could bring files
/// from outside the skill. A folder to install from may be a repository, whose history is left
/// out; in an installed copy it is the owner's, so there it counts.
pub(super) fn files(root: &Path, skip_git: bool) -> R<Files> {
    let refuse = |message: String| Err(("BAD_REQUEST", message));
    let mut files = Files::new();
    let mut size = 0;
    let mut folders = vec![(root.to_owned(), String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|e| failed("read", &folder, &e))?;
        for entry in entries {
            let entry = entry.map_err(|e| failed("read", &folder, &e))?;
            let path = entry.path();
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return refuse(format!("{} has a name that is not text.", path.display()));
            };
            if is_leftover(name) || (skip_git && name == ".git") {
                continue;
            }
            let kind = entry.file_type().map_err(|e| failed("read", &path, &e))?;
            if kind.is_dir() {
                folders.push((path, format!("{prefix}{name}/")));
                if folders.len() > FILES_MAX {
                    return refuse(format!("A skill may have at most {FILES_MAX} folders."));
                }
            } else if kind.is_file() {
                let meta = entry.metadata().map_err(|e| failed("read", &path, &e))?;
                size += meta.len();
                if files.len() == FILES_MAX || size > BYTES_MAX {
                    return refuse(format!(
                        "A skill may have at most {FILES_MAX} files and 10 MB."
                    ));
                }
                let bytes = std::fs::read(&path).map_err(|e| failed("read", &path, &e))?;
                let executable = meta.permissions().mode() & 0o111 != 0;
                files.insert(format!("{prefix}{name}"), File { bytes, executable });
            } else {
                return refuse(format!(
                    "{} is a link or a special file, which a skill cannot have.",
                    path.display()
                ));
            }
        }
    }
    Ok(files)
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(super) fn hashes(files: &Files) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, file)| (path.clone(), hash(&file.bytes)))
        .collect()
}

/// The name of the skill these files are.
pub(super) fn skill_in(files: &Files) -> R<String> {
    let text = files
        .get(SKILL_FILE)
        .and_then(|file| std::str::from_utf8(&file.bytes).ok());
    let problem = match text.map(front) {
        Some(Ok(front)) => return Ok(front.name),
        Some(Err(problem)) => problem,
        None => "SKILL.md must be a text file in the folder itself.",
    };
    Err(("BAD_REQUEST", problem.to_owned()))
}

/// The files of a folder on this Mac that holds a skill.
pub(super) fn source(folder: &Path) -> R<Files> {
    if !folder.is_absolute() || !folder.join(SKILL_FILE).is_file() {
        let message = "Choose a folder with a SKILL.md in it.".to_owned();
        return Err(("BAD_REQUEST", message));
    }
    files(folder, true)
}

#[derive(Clone, Deserialize, Serialize)]
struct Installed {
    /// SHA-256 of each file, as it was installed.
    files: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Lock {
    version: u32,
    skills: BTreeMap<String, Installed>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Installed,
    /// Changed since it was installed.
    Modified,
    /// Files are missing from it.
    NeedsRepair,
    /// Not installed by Organon.
    Own,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Modified => "modified",
            Self::NeedsRepair => "needs-repair",
            Self::Own => "own",
        }
    }
}

/// The skill folder of one agent.
struct Store(PathBuf);

impl Store {
    /// `id` has passed `agent_profiles::is_id`, so it stays inside `agents/`.
    fn new(app_home: &Path, id: &str) -> Self {
        Self(app_home.join("agents").join(id))
    }

    fn folder(&self, slug: &str, enabled: bool) -> PathBuf {
        self.side(enabled).join(slug)
    }

    fn side(&self, enabled: bool) -> PathBuf {
        self.0
            .join(if enabled { "skills" } else { "skills-disabled" })
    }

    fn lock(&self) -> R<Lock> {
        let path = self.0.join(LOCK_FILE);
        let text = match std::fs::read(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Lock {
                    version: 1,
                    skills: BTreeMap::new(),
                });
            }
            Err(error) => return Err(failed("read", &path, &error)),
        };
        serde_json::from_slice::<Lock>(&text)
            .ok()
            .filter(|lock| lock.version == 1 && lock.skills.keys().all(|slug| is_name(slug)))
            .ok_or_else(|| {
                (
                    "CONFLICT",
                    format!("{} cannot be read; fix it by hand.", path.display()),
                )
            })
    }

    fn write_lock(&self, lock: &Lock) -> R<()> {
        let path = self.0.join(LOCK_FILE);
        let staged = self.0.join(".skills-lock.new");
        make_folder(&self.0)?;
        std::fs::write(&staged, format!("{:#}\n", json!(lock)))
            .and_then(|()| std::fs::rename(&staged, &path))
            .map_err(|e| failed("write", &path, &e))
    }

    /// The side an installed skill is on. The owner or the agent can put a folder with its name on
    /// the other side; then each is judged by its files, and neither goes without a yes.
    fn is_enabled(&self, slug: &str) -> bool {
        !exists(&self.folder(slug, false))
    }

    fn has_both(&self, slug: &str) -> bool {
        [true, false]
            .iter()
            .all(|enabled| exists(&self.folder(slug, *enabled)))
    }

    fn state(&self, lock: &Lock, slug: &str, enabled: bool) -> State {
        let Some(installed) = lock.skills.get(slug) else {
            return State::Own;
        };
        let folder = self.folder(slug, enabled);
        if !exists(&folder) {
            return State::NeedsRepair;
        }
        let Ok(found) = files(&folder, false) else {
            return State::Modified;
        };
        let found = hashes(&found);
        if found == installed.files {
            State::Installed
        } else if found
            .iter()
            .all(|(path, hash)| installed.files.get(path) == Some(hash))
        {
            State::NeedsRepair
        } else {
            State::Modified
        }
    }

    fn names(&self, enabled: bool) -> R<Vec<String>> {
        let side = self.side(enabled);
        let entries = match std::fs::read_dir(&side) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("read", &side, &error)),
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        Ok(names)
    }

    fn list(&self, library: &Library) -> R<Value> {
        let lock = self.lock()?;
        let mut rows = std::collections::BTreeSet::new();
        for slug in lock.skills.keys() {
            rows.insert((slug.clone(), self.is_enabled(slug)));
        }
        for enabled in [true, false] {
            rows.extend(self.names(enabled)?.into_iter().map(|slug| (slug, enabled)));
        }
        let skills: Vec<Value> = rows
            .into_iter()
            .map(|(slug, enabled)| {
                let state = self.state(&lock, &slug, enabled);
                let front = read_front(&self.folder(&slug, enabled), &slug);
                let revision = (state == State::Installed)
                    .then(|| files(&self.folder(&slug, enabled), false).ok())
                    .flatten()
                    .and_then(|copy| library.revision_of(&slug, &copy));
                json!({
                    "slug": slug,
                    "enabled": enabled,
                    "state": state.name(),
                    "revision": revision,
                    "description": front.as_ref().ok().map(|front| &front.description),
                    "problem": front.as_ref().err(),
                })
            })
            .collect();
        Ok(json!({ "skills": skills, "limit": LIMIT }))
    }

    /// Copies the skill in `source` to the agent. The skill it already has from Organon is
    /// replaced and stays switched on or off; a changed one only with `replace_modified`.
    fn install(&self, source: &Path, replace_modified: bool) -> R<()> {
        let copy = self::source(source)?;
        let slug = skill_in(&copy)?;

        let mut lock = self.lock()?;
        let known = lock.skills.contains_key(&slug);
        if !known {
            if [true, false]
                .iter()
                .any(|on| exists(&self.folder(&slug, *on)))
            {
                return Err((
                    "CONFLICT",
                    format!("This agent already has a skill of its own named {slug}."),
                ));
            }
            if lock.skills.len() >= LIMIT {
                let message = format!("An agent can have at most {LIMIT} skills.");
                return Err(("BAD_REQUEST", message));
            }
        } else if self.has_both(&slug) {
            return Err(twice(&slug));
        }
        let enabled = self.is_enabled(&slug);
        if known && !replace_modified && self.state(&lock, &slug, enabled) == State::Modified {
            return Err(changed(&slug));
        }
        let target = self.folder(&slug, enabled);
        let before = lock.clone();
        let installed = Installed {
            files: hashes(&copy),
        };
        lock.skills.insert(slug, installed);

        // Written beside its place first, so that only renames are left once the lock names it.
        let tag = js::random_uuid().ok_or_else(|| {
            let message = "Could not name a temporary folder.".to_owned();
            ("INTERNAL_SERVER_ERROR", message)
        })?;
        let staged = self.0.join(format!(".new-{tag}"));
        let done = write_files(&staged, &copy)
            .and_then(|()| make_folder(&self.side(enabled)))
            .and_then(|()| self.write_lock(&lock))
            .and_then(|()| {
                swap(&staged, &target, &self.0.join(format!(".old-{tag}")))
                    .inspect_err(|_| drop(self.write_lock(&before)))
            });
        let _ = std::fs::remove_dir_all(&staged);
        done
    }

    fn set_enabled(&self, slug: &str, enabled: bool) -> R<()> {
        let (from, to) = (self.folder(slug, !enabled), self.folder(slug, enabled));
        match (exists(&from), exists(&to)) {
            (false, true) => Ok(()),
            (false, false) => Err(missing(slug)),
            (true, true) => Err(twice(slug)),
            (true, false) => {
                make_folder(&self.side(enabled))?;
                std::fs::rename(&from, &to).map_err(|e| failed("move", &from, &e))
            }
        }
    }

    /// Removes the skill on one side; one that was changed or is not ours with `remove_modified`.
    fn remove(&self, slug: &str, enabled: bool, remove_modified: bool) -> R<()> {
        let mut lock = self.lock()?;
        let folder = self.folder(slug, enabled);
        let elsewhere = exists(&self.folder(slug, !enabled));
        if !exists(&folder) && (elsewhere || !lock.skills.contains_key(slug)) {
            return Err(missing(slug));
        }
        let state = self.state(&lock, slug, enabled);
        if matches!(state, State::Own | State::Modified) && !remove_modified {
            return Err(changed(slug));
        }
        match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(failed("remove", &folder, &error));
            }
            _ => {}
        }
        if !elsewhere && lock.skills.remove(slug).is_some() {
            self.write_lock(&lock)?;
        }
        Ok(())
    }

    /// What goes with a deleted agent. Skills changed by hand, or not ours, stay on disk.
    fn forget(&self) -> R<()> {
        for slug in self.lock()?.skills.into_keys() {
            for enabled in [true, false] {
                match self.remove(&slug, enabled, false) {
                    Ok(()) | Err(("PRECONDITION_FAILED" | "NOT_FOUND", _)) => {}
                    Err(refusal) => return Err(refusal),
                }
            }
        }
        let empty = self.lock()?.skills.is_empty();
        if empty {
            let _ = std::fs::remove_file(self.0.join(LOCK_FILE));
        }
        let _ = std::fs::remove_dir_all(self.0.join(".claude-plugin"));
        // Only folders that are empty by now.
        for folder in [self.side(true), self.side(false), self.0.clone()] {
            let _ = std::fs::remove_dir(folder);
        }
        Ok(())
    }
}

/// Its own code, so that the app can ask for the yes.
fn changed(slug: &str) -> Refusal {
    (
        "PRECONDITION_FAILED",
        format!("{slug} was changed by hand. Replacing or removing it loses those changes."),
    )
}

fn twice(slug: &str) -> Refusal {
    (
        "CONFLICT",
        format!("This agent has two skills named {slug}. Remove one of them first."),
    )
}

/// Puts `staged` in the place of `target`, which comes back when that fails.
fn swap(staged: &Path, target: &Path, old: &Path) -> R<()> {
    let replaces = exists(target);
    if replaces {
        std::fs::rename(target, old).map_err(|e| failed("replace", target, &e))?;
    }
    std::fs::rename(staged, target).map_err(|error| {
        if replaces {
            let _ = std::fs::rename(old, target);
        }
        failed("write", target, &error)
    })?;
    let _ = std::fs::remove_dir_all(old);
    Ok(())
}

fn missing(slug: &str) -> Refusal {
    (
        "NOT_FOUND",
        format!("This agent has no skill named {slug}."),
    )
}

/// Also true for a link whose target is gone.
pub(super) fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Private, as the rest of what Organon keeps about its agents.
pub(super) fn make_folder(path: &Path) -> R<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| failed("create", path, &e))
}

pub(super) fn write_files(root: &Path, files: &Files) -> R<()> {
    make_folder(root)?;
    for (name, file) in files {
        let path = root.join(name);
        make_folder(path.parent().unwrap_or(root))?;
        let mode = if file.executable { 0o755 } else { 0o644 };
        std::fs::write(&path, &file.bytes)
            .and_then(|()| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)))
            .map_err(|e| failed("write", &path, &e))?;
    }
    Ok(())
}

/// The skills an agent brings to a chat.
#[derive(Default)]
pub(crate) struct ChatSkills {
    /// Each skill's `SKILL.md` and description.
    skills: Vec<(PathBuf, String)>,
    /// The agent's folder as a Claude Code plugin, whose `skills/` Claude reads by itself.
    pub(crate) plugin: Option<PathBuf>,
}

impl ChatSkills {
    /// The list for an agent whose CLI does not load the folder, after OpenBot's
    /// `homeSkillInstructions`: the model reads the file when a task matches. Empty without skills.
    pub(crate) fn instructions(&self) -> String {
        if self.skills.is_empty() {
            return String::new();
        }
        let rows = self.skills.iter().map(|(file, description)| {
            let text = description.split_whitespace().collect::<Vec<_>>().join(" ");
            let short = match text.char_indices().nth(SHORT_DESCRIPTION) {
                Some((end, _)) => format!("{}…", &text[..end]),
                None => text,
            };
            format!("- {}: {short}", file.display())
        });
        format!(
            "You have skills, which your CLI does not load by itself. When a task matches the description of one, or the user names it, read its SKILL.md first and follow it:\n{}",
            rows.collect::<Vec<_>>().join("\n")
        )
    }
}

/// The skills that are on for the agent a chat runs as. What cannot be read leaves the chat
/// without it, not without a start, as for memory.
pub(crate) fn for_chat(app_home: &Path, id: &str) -> ChatSkills {
    if !agent_profiles::is_id(id) {
        return ChatSkills::default();
    }
    let store = Store::new(app_home, id);
    let names = store.names(true).unwrap_or_else(|(_, message)| {
        eprintln!("[skills] {message}");
        Vec::new()
    });
    let skills: Vec<_> = names
        .iter()
        .filter_map(|slug| {
            let folder = store.folder(slug, true);
            match read_front(&folder, slug) {
                Ok(front) => Some((folder.join(SKILL_FILE), front.description)),
                Err(problem) => {
                    eprintln!("[skills] {}: {problem}", folder.display());
                    None
                }
            }
        })
        .collect();
    let plugin = (!skills.is_empty())
        .then(|| plugin(&store))
        .and_then(|made| {
            made.inspect_err(|(_, message)| eprintln!("[skills] {message}"))
                .ok()
        });
    ChatSkills { skills, plugin }
}

fn plugin(store: &Store) -> R<PathBuf> {
    let folder = store.0.join(".claude-plugin");
    let manifest = folder.join("plugin.json");
    let text = format!("{}\n", json!({ "name": PLUGIN }));
    if std::fs::read_to_string(&manifest).ok().as_ref() != Some(&text) {
        make_folder(&folder)?;
        let staged = folder.join(".plugin.new");
        std::fs::write(&staged, text)
            .and_then(|()| std::fs::rename(&staged, &manifest))
            .map_err(|e| failed("write", &manifest, &e))?;
    }
    Ok(store.0.clone())
}

/// A skill, as the review of an agent's chat sees it.
pub(crate) struct Known {
    pub(crate) slug: String,
    pub(crate) description: String,
    pub(crate) can_update: bool,
}

/// The text of a skill that the review reads or writes.
pub(crate) struct Text {
    pub(crate) description: String,
    pub(crate) instructions: String,
    /// Its revision, or the one it was written from; 0 for a new skill.
    pub(crate) revision: u32,
}

/// The library's latest revision of a skill, when the agent uses it as it is. A skill that is off,
/// was changed by hand or stays at an older version is the owner's choice, and not updated.
fn in_use(library: &Library, skill: &Value) -> R<Option<u32>> {
    if skill["enabled"] != true || skill["state"] != State::Installed.name() {
        return Ok(None);
    }
    let slug = skill["slug"].as_str().unwrap_or_default();
    let latest = library.latest(slug)?;
    Ok(latest.filter(|latest| skill["revision"] == *latest))
}

/// The agent's skills, then the others in the library, whose names are taken; and whether the agent
/// can get another. A skill with more than `max` characters is not updated.
pub(crate) fn known(app_home: &Path, id: &str, max: usize) -> R<(Vec<Known>, bool)> {
    if !agent_profiles::is_id(id) {
        return Err(("NOT_FOUND", format!("No agent {id}")));
    }
    let (store, library) = (Store::new(app_home, id), Library::new(app_home));
    let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut skills: Vec<Known> = Vec::new();
    for list in [store.list(&library)?, library.list()?] {
        for skill in list["skills"].as_array().into_iter().flatten() {
            let slug = skill["slug"].as_str().unwrap_or_default();
            if skills.iter().any(|known| known.slug == slug) {
                continue;
            }
            let can_update = in_use(&library, skill)?.is_some()
                && latest(&library, slug)
                    .is_ok_and(|text| text.instructions.chars().count() <= max);
            skills.push(Known {
                slug: slug.to_owned(),
                description: skill["description"].as_str().unwrap_or_default().to_owned(),
                can_update,
            });
        }
    }
    let room = store.lock()?.skills.len() < LIMIT;
    Ok((skills, room))
}

fn latest(library: &Library, slug: &str) -> R<Text> {
    let found = library.get(slug, None)?;
    if let Some(problem) = found["problem"].as_str() {
        return Err(("CONFLICT", problem.to_owned()));
    }
    let text = |key: &str| found[key].as_str().unwrap_or_default().to_owned();
    Ok(Text {
        description: text("description"),
        instructions: text("instructions"),
        revision: found["revision"]
            .as_u64()
            .and_then(|revision| revision.try_into().ok())
            .unwrap_or_default(),
    })
}

/// Whether the agent can still get the revision that follows `from`.
fn takes(store: &Store, library: &Library, slug: &str, from: u32) -> R<()> {
    let list = store.list(library)?;
    let mut skills = list["skills"].as_array().into_iter().flatten();
    let has = skills.find(|skill| skill["slug"] == slug);
    let message = match has {
        None if from == 0 && library.latest(slug)?.is_some() => {
            format!("There is already a skill named {slug}.")
        }
        None if from == 0 && store.lock()?.skills.len() >= LIMIT => {
            format!("An agent can have at most {LIMIT} skills.")
        }
        None if from == 0 => return Ok(()),
        Some(_) if from == 0 => format!("This agent already has a skill named {slug}."),
        Some(skill) if !store.has_both(slug) && in_use(library, skill)? == Some(from) => {
            return Ok(());
        }
        _ => format!("This agent no longer uses the version of {slug} that this lesson is for."),
    };
    Err(("CONFLICT", message))
}

/// What a lesson is to be written into: the skill's text, or an empty one for a new skill.
pub(crate) fn to_write(app_home: &Path, id: &str, slug: &str, update: bool) -> R<Text> {
    let (store, library) = (Store::new(app_home, id), Library::new(app_home));
    let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let text = if update {
        latest(&library, slug)?
    } else {
        Text {
            description: String::new(),
            instructions: String::new(),
            revision: 0,
        }
    };
    takes(&store, &library, slug, text.revision)?;
    Ok(text)
}

/// Saves a skill the review wrote as the next revision, and gives it to the agent. Nothing is
/// saved when the agent could not get it.
pub(crate) fn save_learned(
    app_home: &Path,
    db: &Path,
    id: &str,
    slug: &str,
    text: &Text,
) -> R<u32> {
    let (store, library) = (Store::new(app_home, id), Library::new(app_home));
    let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let exists = crate::db::open_read_only(db)
        .ok()
        .and_then(|conn| agent_profiles::exists(&conn, id).ok())
        .unwrap_or(false);
    if !agent_profiles::is_id(id) || !exists {
        return Err(("NOT_FOUND", format!("No agent {id}")));
    }
    takes(&store, &library, slug, text.revision)?;
    let saved = library.write(slug, &text.description, &text.instructions, text.revision)?;
    let folder = saved["path"].as_str().unwrap_or_default();
    store.install(Path::new(folder), false)?;
    Ok(text.revision + 1)
}

/// Removes a deleted agent's skills. The agent is gone already, so a failure is only logged.
pub(super) async fn forget(ctx: &Ctx, id: String) {
    let Some(home) = ctx.app_home().filter(|_| !ctx.paths_not_unicode) else {
        return;
    };
    let done = tokio::task::spawn_blocking(move || {
        let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        Store::new(Path::new(&home), &id).forget()
    });
    if let Ok(Err((_, message))) = done.await {
        eprintln!("[skills] {message}");
    }
}

/// Runs `change` in the agent's folder and answers with its skills after it.
async fn change(
    ctx: &Ctx,
    call: &Call,
    change: impl FnOnce(&Store, &Map<String, Value>) -> Option<R<()>> + Send + 'static,
) -> Answer {
    let home = ctx.app_home().filter(|_| !ctx.paths_not_unicode);
    let (Some(home), Some(db), Some(input)) =
        (home, ctx.db_path.clone(), super::input::object(call))
    else {
        return Answer::Original;
    };
    let Some(id) = agent_profiles::id_of(&input) else {
        return Answer::Original;
    };
    let done = tokio::task::spawn_blocking(move || {
        let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        // Inside the lock, so that a deleted agent's folder is not made again.
        let known = crate::db::open_read_only(&db)
            .ok()
            .and_then(|conn| agent_profiles::exists(&conn, &id).ok())?;
        if !known {
            let message = format!("No agent {id}");
            return Some(Outcome::Refused("NOT_FOUND", message));
        }
        let store = Store::new(Path::new(&home), &id);
        let library = Library::new(Path::new(&home));
        Some(
            match change(&store, &input)?.and_then(|()| store.list(&library)) {
                Ok(skills) => Outcome::Value(skills),
                Err((code, message)) => Outcome::Refused(code, message),
            },
        )
    })
    .await;
    agent_profiles::answer(done.ok().flatten(), &call.path)
}

pub(super) fn slug_of(input: &Map<String, Value>) -> Option<&str> {
    input.get("slug")?.as_str().filter(|slug| is_name(slug))
}

/// A yes that may be left out.
fn yes(input: &Map<String, Value>, key: &str) -> Option<bool> {
    input.get(key).map_or(Some(false), Value::as_bool)
}

pub async fn list(ctx: Ctx, call: Call) -> Answer {
    change(&ctx, &call, |_, _| Some(Ok(()))).await
}

pub async fn install(ctx: Ctx, call: Call) -> Answer {
    change(&ctx, &call, |store, input| {
        let source = Path::new(input.get("path")?.as_str()?);
        Some(store.install(source, yes(input, "replaceModified")?))
    })
    .await
}

pub async fn set_enabled(ctx: Ctx, call: Call) -> Answer {
    change(&ctx, &call, |store, input| {
        Some(store.set_enabled(slug_of(input)?, input.get("enabled")?.as_bool()?))
    })
    .await
}

pub async fn remove(ctx: Ctx, call: Call) -> Answer {
    change(&ctx, &call, |store, input| {
        let enabled = input.get("enabled")?.as_bool()?;
        Some(store.remove(slug_of(input)?, enabled, yes(input, "removeModified")?))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        dir: tempfile::TempDir,
        store: Store,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("dir");
        let store = Store::new(dir.path(), "dev");
        Fixture { dir, store }
    }

    impl Fixture {
        /// A skill folder to install from.
        fn source(&self, name: &str, body: &str) -> PathBuf {
            let folder = self.dir.path().join("sources").join(name);
            std::fs::create_dir_all(folder.join("scripts")).expect("folder");
            let text =
                format!("---\nname: {name}\ndescription: >-\n  Does\n  {name}.\n---\n{body}");
            std::fs::write(folder.join(SKILL_FILE), text).expect("skill");
            let script = folder.join("scripts/run.sh");
            std::fs::write(&script, "echo hi\n").expect("script");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("mode");
            folder
        }

        fn list(&self) -> R<Value> {
            self.store.list(&Library::new(self.dir.path()))
        }

        fn rows(&self) -> Vec<(String, bool, String)> {
            let listed = self.list().expect("list");
            let rows = listed["skills"].as_array().expect("skills").iter();
            rows.map(|row| {
                (
                    row["slug"].as_str().expect("slug").to_owned(),
                    row["enabled"].as_bool().expect("enabled"),
                    row["state"].as_str().expect("state").to_owned(),
                )
            })
            .collect()
        }
    }

    fn row(slug: &str, enabled: bool, state: &str) -> (String, bool, String) {
        (slug.to_owned(), enabled, state.to_owned())
    }

    fn code<T>(result: R<T>) -> &'static str {
        result.err().map_or("ok", |(code, _)| code)
    }

    #[test]
    fn a_skill_is_installed_switched_updated_and_removed() {
        let f = fixture();
        let source = f.source("notes", "One.");
        std::fs::create_dir_all(source.join(".git")).expect("git");
        for n in 0..=FILES_MAX {
            std::fs::write(source.join(format!(".git/{n}")), "x").expect("history");
        }
        std::fs::write(source.join(".DS_Store"), "x").expect("finder");
        f.store.install(&source, false).expect("install");
        assert_eq!(f.rows(), [row("notes", true, "installed")]);
        let listed = f.list().expect("list");
        assert_eq!(listed["skills"][0]["description"], "Does notes.");
        let copy = f.store.folder("notes", true);
        assert!(!copy.join(".git").exists() && !copy.join(".DS_Store").exists());
        let mode = std::fs::metadata(copy.join("scripts/run.sh")).expect("script");
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);

        f.store.set_enabled("notes", false).expect("off");
        f.store.set_enabled("notes", false).expect("off twice");
        assert_eq!(f.rows(), [row("notes", false, "installed")]);
        assert!(for_chat(f.dir.path(), "dev").plugin.is_none());

        // An update keeps it off, and drops the file the new version no longer has.
        f.source("notes", "Two.");
        std::fs::remove_dir_all(source.join("scripts")).expect("scripts");
        f.store.install(&source, false).expect("update");
        assert_eq!(f.rows(), [row("notes", false, "installed")]);
        assert!(!f.store.folder("notes", false).join("scripts").exists());

        f.store.remove("notes", false, false).expect("remove");
        assert!(f.rows().is_empty());
        assert_eq!(code(f.store.remove("notes", true, true)), "NOT_FOUND");
        assert_eq!(code(f.store.set_enabled("notes", true)), "NOT_FOUND");
        // Nothing temporary is left beside the lock.
        let left: Vec<_> = std::fs::read_dir(&f.store.0)
            .expect("folder")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn changes_by_hand_are_kept_until_a_yes() {
        let f = fixture();
        let source = f.source("notes", "One.");
        f.store.install(&source, false).expect("install");
        let text = f.store.folder("notes", true).join(SKILL_FILE);
        let mine = format!("{}Mine.", std::fs::read_to_string(&text).expect("read"));
        std::fs::write(&text, &mine).expect("edit");
        assert_eq!(f.rows(), [row("notes", true, "modified")]);
        assert_eq!(code(f.store.install(&source, false)), "PRECONDITION_FAILED");
        assert_eq!(
            code(f.store.remove("notes", true, false)),
            "PRECONDITION_FAILED"
        );
        // Switching moves the changed copy, and deleting the agent leaves it.
        f.store.set_enabled("notes", false).expect("off");
        f.store.set_enabled("notes", true).expect("on");
        f.store
            .install(&f.source("clean", ""), false)
            .expect("second");
        f.store.forget().expect("forget");
        assert_eq!(std::fs::read_to_string(&text).expect("kept"), mine);
        assert_eq!(f.rows(), [row("notes", true, "modified")]);

        f.store.install(&source, true).expect("replace");
        assert_eq!(f.rows(), [row("notes", true, "installed")]);
        // A missing file is repaired without a yes, since nothing is lost.
        std::fs::remove_file(f.store.folder("notes", true).join("scripts/run.sh")).expect("gone");
        assert_eq!(f.rows(), [row("notes", true, "needs-repair")]);
        f.store.install(&source, false).expect("repair");
        assert_eq!(f.rows(), [row("notes", true, "installed")]);
        f.store.forget().expect("forget");
        assert!(!f.store.0.exists());
    }

    #[test]
    fn the_agents_own_skills_are_listed_and_never_overwritten() {
        let f = fixture();
        let source = f.source("notes", "One.");
        let own = f.store.folder("notes", true);
        std::fs::create_dir_all(&own).expect("own");
        std::fs::write(own.join(SKILL_FILE), "no block").expect("own");
        assert_eq!(f.rows(), [row("notes", true, "own")]);
        assert!(f.list().expect("list")["skills"][0]["problem"].is_string());
        assert_eq!(code(f.store.install(&source, true)), "CONFLICT");
        assert_eq!(
            code(f.store.remove("notes", true, false)),
            "PRECONDITION_FAILED"
        );
        // One that cannot be read does not reach a chat.
        assert!(for_chat(f.dir.path(), "dev").instructions().is_empty());
        f.store.remove("notes", true, true).expect("remove");
        assert!(f.rows().is_empty());
    }

    #[test]
    fn two_folders_of_one_name_are_told_apart() {
        let f = fixture();
        let source = f.source("notes", "One.");
        f.store.install(&source, false).expect("install");
        let draft = f.store.folder("notes", false);
        std::fs::create_dir_all(&draft).expect("draft");
        std::fs::write(draft.join(SKILL_FILE), "draft").expect("draft");
        assert_eq!(
            f.rows(),
            [
                row("notes", false, "modified"),
                row("notes", true, "installed")
            ]
        );
        assert_eq!(code(f.store.install(&source, true)), "CONFLICT");
        assert_eq!(
            code(f.store.remove("notes", false, false)),
            "PRECONDITION_FAILED"
        );
        // Removing one leaves the other, and the agent's end leaves the draft.
        f.store.forget().expect("forget");
        assert_eq!(f.rows(), [row("notes", false, "modified")]);
        assert_eq!(code(f.store.remove("notes", true, true)), "NOT_FOUND");
        assert!(draft.exists());
        f.store.remove("notes", false, true).expect("remove");
        assert!(f.rows().is_empty());
    }

    #[test]
    fn a_failed_update_leaves_the_skill_as_it_was() {
        let f = fixture();
        let source = f.source("notes", "One.");
        f.store.install(&source, false).expect("install");
        let side = f.store.side(true);
        let mode = |mode| std::fs::set_permissions(&side, std::fs::Permissions::from_mode(mode));
        f.source("notes", "Two.");
        mode(0o500).expect("read only");
        assert_eq!(
            code(f.store.install(&source, false)),
            "INTERNAL_SERVER_ERROR"
        );
        mode(0o700).expect("writable");
        assert_eq!(f.rows(), [row("notes", true, "installed")]);
        f.store.install(&source, false).expect("again");
        let text = std::fs::read_to_string(side.join("notes").join(SKILL_FILE)).expect("text");
        assert!(text.ends_with("Two."));
    }

    #[test]
    fn bad_skills_are_refused_before_anything_is_written() {
        let f = fixture();
        let refused = |text: &str| {
            let folder = f.source("bad", "");
            std::fs::write(folder.join(SKILL_FILE), text).expect("skill");
            code(f.store.install(&folder, false))
        };
        for text in [
            "name: bad\ndescription: x\n",
            "---\nname: bad\ndescription: x\n",
            "---\nname: bad\n---\n",
            "---\nname: ../bad\ndescription: x\n---\n",
            "---\nname: bad\ndescription: ' '\n---\n",
            "---\nname: bad\ndescription: a: b\n---\n",
            &format!("---\nname: bad\ndescription: {}\n---\n", "x".repeat(1_025)),
        ] {
            assert_eq!(refused(text), "BAD_REQUEST", "{text}");
        }
        let linked = f.source("linked", "");
        std::os::unix::fs::symlink("/etc/hosts", linked.join("hosts")).expect("link");
        assert_eq!(code(f.store.install(&linked, false)), "BAD_REQUEST");
        let many = f.source("many", "");
        for n in 0..FILES_MAX {
            std::fs::write(many.join(n.to_string()), "").expect("file");
        }
        assert_eq!(code(f.store.install(&many, false)), "BAD_REQUEST");
        assert_eq!(
            code(f.store.install(Path::new("sources"), false)),
            "BAD_REQUEST"
        );
        assert!(!f.store.0.exists());

        for n in 0..LIMIT {
            f.store
                .install(&f.source(&format!("s{n}"), ""), false)
                .expect("room");
        }
        assert_eq!(
            code(f.store.install(&f.source("more", ""), false)),
            "BAD_REQUEST"
        );
        f.store
            .install(&f.source("s1", "New."), false)
            .expect("update at the limit");

        std::fs::write(f.store.0.join(LOCK_FILE), "{ no").expect("lock");
        assert_eq!(code(f.list()), "CONFLICT");
        assert_eq!(code(f.store.remove("s1", true, true)), "CONFLICT");
    }

    #[test]
    fn a_chat_gets_the_skills_that_are_on() {
        let f = fixture();
        for name in ["notes", "off"] {
            f.store
                .install(&f.source(name, ""), false)
                .expect("install");
        }
        f.store.set_enabled("off", false).expect("off");
        let skills = for_chat(f.dir.path(), "dev");
        let told = skills.instructions();
        let file = f.store.folder("notes", true).join(SKILL_FILE);
        assert!(
            told.ends_with(&format!(":\n- {}: Does notes.", file.display())),
            "{told}"
        );
        assert_eq!(skills.plugin.as_deref(), Some(f.store.0.as_path()));
        let manifest = std::fs::read_to_string(f.store.0.join(".claude-plugin/plugin.json"));
        assert_eq!(manifest.expect("manifest"), "{\"name\":\"agent\"}\n");
        // A pipe never ends, and a cut-off manifest is written again.
        let pipe = f.store.folder("pipe", true);
        std::fs::create_dir(&pipe).expect("folder");
        let made = std::process::Command::new("mkfifo")
            .arg(pipe.join(SKILL_FILE))
            .status();
        assert!(made.expect("mkfifo").success());
        let manifest = f.store.0.join(".claude-plugin/plugin.json");
        std::fs::write(&manifest, "").expect("cut off");
        assert_eq!(for_chat(f.dir.path(), "dev").instructions(), told);
        assert_ne!(std::fs::metadata(&manifest).expect("manifest").len(), 0);
        for id in ["other", "../dev"] {
            assert!(for_chat(f.dir.path(), id).instructions().is_empty());
        }
    }
}
