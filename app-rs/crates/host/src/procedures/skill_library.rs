//! The skills kept on this Mac for any agent (phase 19 step 10), after OpenBot's local skill
//! library (local-skill-library.ts): every save is a new revision, and no revision changes.
//!
//! A revision is a skill folder, `~/.organon/skill-library/<name>/<revision>/`, so an agent gets
//! one as it gets any other folder (`agentProfiles.installSkill`). Saving changes no agent.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use serde_json::{Map, Value, json};

use super::agent_profiles::{self, Outcome};
use super::agent_skills::{
    CHANGING, File, Files, R, Refusal, SKILL_FILE, exists, failed, files, front, is_name,
    read_front, skill_in, slug_of, split, write_files,
};
use super::{Answer, Ctx};
use crate::js;
use crate::trpc::Call;

pub(super) struct Library(PathBuf);

impl Library {
    pub(super) fn new(app_home: &Path) -> Self {
        Self(app_home.join("skill-library"))
    }

    fn folder(&self, slug: &str, revision: u32) -> PathBuf {
        self.0.join(slug).join(revision.to_string())
    }

    /// Oldest first; empty for a skill that is not there.
    fn revisions(&self, slug: &str) -> R<Vec<u32>> {
        let folder = self.0.join(slug);
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed("read", &folder, &error)),
        };
        let mut revisions: Vec<u32> = entries
            .filter_map(|entry| {
                let name = entry.ok()?.file_name().into_string().ok()?;
                let revision = name.parse::<u32>().ok()?;
                (revision > 0 && revision.to_string() == name).then_some(revision)
            })
            .collect();
        revisions.sort_unstable();
        Ok(revisions)
    }

    pub(super) fn latest(&self, slug: &str) -> R<Option<u32>> {
        Ok(self.revisions(slug)?.pop())
    }

    /// The newest revision with exactly these files.
    pub(super) fn revision_of(&self, slug: &str, copy: &Files) -> Option<u32> {
        let revisions = self.revisions(slug).ok()?;
        revisions.into_iter().rev().find(|revision| {
            files(&self.folder(slug, *revision), false).is_ok_and(|found| found == *copy)
        })
    }

    pub(super) fn list(&self) -> R<Value> {
        let entries = match std::fs::read_dir(&self.0) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(json!({"skills": []})),
            Err(error) => return Err(failed("read", &self.0, &error)),
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| is_name(name))
            .collect();
        names.sort();
        let mut skills = Vec::new();
        for slug in names {
            let Some(revision) = self.latest(&slug)? else {
                continue;
            };
            let folder = self.folder(&slug, revision);
            let front = read_front(&folder, &slug);
            skills.push(json!({
                "slug": slug,
                "revision": revision,
                "path": folder,
                "description": front.as_ref().ok().map(|front| &front.description),
                "problem": front.as_ref().err(),
            }));
        }
        Ok(json!({ "skills": skills }))
    }

    /// One revision, the latest when none is asked for.
    pub(super) fn get(&self, slug: &str, revision: Option<u32>) -> R<Value> {
        let revisions = self.revisions(slug)?;
        let Some(latest) = revisions.last().copied() else {
            return Err(missing(slug));
        };
        let revision = revision.unwrap_or(latest);
        if !revisions.contains(&revision) {
            let message = format!("{slug} has no version {revision}; the latest is {latest}.");
            return Err(("NOT_FOUND", message));
        }
        let folder = self.folder(slug, revision);
        // One that was damaged on disk still answers, with its history.
        let found = files(&folder, false);
        let problem = match &found {
            Err((_, message)) => Some(message.clone()),
            Ok(_) => read_front(&folder, slug).err().map(str::to_owned),
        };
        let found = found.unwrap_or_default();
        let text = found
            .get(SKILL_FILE)
            .filter(|_| problem.is_none())
            .and_then(|file| std::str::from_utf8(&file.bytes).ok())
            .unwrap_or_default();
        let description = front(text).map_or(String::new(), |front| front.description);
        let instructions = split(text).map_or("", |(_, instructions)| js::trim(instructions));
        let history: Vec<Value> = revisions
            .iter()
            .rev()
            .map(
                |revision| json!({"revision": revision, "savedAt": self.saved_at(slug, *revision)}),
            )
            .collect();
        Ok(json!({
            "slug": slug,
            "revision": revision,
            "path": folder,
            "description": description,
            "instructions": instructions,
            "problem": problem,
            "files": found.keys().collect::<Vec<_>>(),
            "revisions": history,
        }))
    }

    /// Milliseconds since 1970. Nothing is written to a revision's folder after it is saved.
    fn saved_at(&self, slug: &str, revision: u32) -> Option<u64> {
        let saved = std::fs::metadata(self.folder(slug, revision)).ok()?;
        let since = saved.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
        u64::try_from(since.ok()?.as_millis()).ok()
    }

    /// Refuses when `expected`, the revision a writer started from (0 for a new skill), is not the
    /// latest: of two writers, the second hears of the first instead of undoing its change.
    fn expect(&self, slug: &str, expected: u32) -> R<()> {
        let latest = self.latest(slug)?.unwrap_or(0);
        let message = match (latest, expected) {
            _ if latest == expected => return Ok(()),
            (0, _) => return Err(missing(slug)),
            (_, 0) => format!("There is already a skill named {slug} (version {latest})."),
            _ => format!(
                "{slug} is at version {latest} by now, not {expected}. Read it again before you save."
            ),
        };
        Err(("CONFLICT", message))
    }

    fn save(&self, files: &Files, expected: u32) -> R<Value> {
        let slug = skill_in(files)?;
        self.expect(&slug, expected)?;
        let revision = expected + 1;
        let tag = js::random_uuid().ok_or_else(|| {
            let message = "Could not name a temporary folder.".to_owned();
            ("INTERNAL_SERVER_ERROR", message)
        })?;
        let staged = self.0.join(&slug).join(format!(".new-{tag}"));
        let target = self.folder(&slug, revision);
        let done = write_files(&staged, files).and_then(|()| {
            std::fs::rename(&staged, &target).map_err(|e| failed("write", &target, &e))
        });
        let _ = std::fs::remove_dir_all(&staged);
        done.and_then(|()| self.get(&slug, Some(revision)))
    }

    /// Saves what the app's form holds: the text of `SKILL.md`. A skill's other files, and what
    /// else the block at the top says, stay as they were.
    pub(super) fn write(
        &self,
        slug: &str,
        description: &str,
        instructions: &str,
        expected: u32,
    ) -> R<Value> {
        let refuse = |message: &str| Err(("BAD_REQUEST", message.to_owned()));
        let (description, instructions) = (js::trim(description), js::trim(instructions));
        if instructions.is_empty() {
            return refuse("Write the skill's instructions.");
        }
        self.expect(slug, expected)?;
        let mut copy = match expected {
            0 => Files::new(),
            _ => files(&self.folder(slug, expected), false)?,
        };
        let block = match copy.get(SKILL_FILE) {
            None => format!("name: {slug}\ndescription: {}\n", json!(description)),
            Some(file) => std::str::from_utf8(&file.bytes)
                .ok()
                .and_then(|text| split(text).ok())
                .map(|(block, _)| with_description(block, description))
                .unwrap_or_default(),
        };
        let text = format!("---\n{block}---\n\n{instructions}\n");
        // A block can be written in ways the line above does not know, and a name can be no name.
        match front(&text) {
            Err(problem) => return refuse(problem),
            Ok(front) if front.name != slug || front.description != description => {
                return refuse("This SKILL.md cannot be changed here. Save it from a folder.");
            }
            Ok(_) => {}
        }
        let executable = false;
        let bytes = text.into_bytes();
        copy.insert(SKILL_FILE.to_owned(), File { bytes, executable });
        self.save(&copy, expected)
    }

    fn remove(&self, slug: &str) -> R<Value> {
        let folder = self.0.join(slug);
        if !exists(&folder) {
            return Err(missing(slug));
        }
        std::fs::remove_dir_all(&folder).map_err(|e| failed("remove", &folder, &e))?;
        self.list()
    }
}

fn missing(slug: &str) -> Refusal {
    (
        "NOT_FOUND",
        format!("There is no skill named {slug} in the library."),
    )
}

/// `block` with another description, and every other line as it is. A value goes on over the
/// lines that start with a space.
fn with_description(block: &str, description: &str) -> String {
    let mut text = String::new();
    let mut inside = false;
    for line in block.split_inclusive('\n') {
        if !line.starts_with(char::is_whitespace) {
            inside = line.starts_with("description:");
            if inside {
                text.push_str(&format!("description: {}\n", json!(description)));
            }
        }
        if !inside {
            text.push_str(line);
        }
    }
    text
}

fn revision_in(input: &Map<String, Value>, key: &str) -> Option<u32> {
    input.get(key)?.as_u64()?.try_into().ok()
}

async fn run(
    ctx: &Ctx,
    call: &Call,
    input: Option<Map<String, Value>>,
    run: impl FnOnce(&Library, &Map<String, Value>) -> Option<R<Value>> + Send + 'static,
) -> Answer {
    let home = ctx.app_home().filter(|_| !ctx.paths_not_unicode);
    let (Some(home), Some(input)) = (home, input) else {
        return Answer::Original;
    };
    let done = tokio::task::spawn_blocking(move || {
        let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        Some(match run(&Library::new(Path::new(&home)), &input)? {
            Ok(value) => Outcome::Value(value),
            Err((code, message)) => Outcome::Refused(code, message),
        })
    })
    .await;
    agent_profiles::answer(done.ok().flatten(), &call.path)
}

pub async fn list(ctx: Ctx, call: Call) -> Answer {
    run(&ctx, &call, Some(Map::new()), |library, _| {
        Some(library.list())
    })
    .await
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    run(
        &ctx,
        &call,
        super::input::object(&call),
        |library, input| {
            let revision = match input.get("revision") {
                None => None,
                Some(_) => Some(revision_in(input, "revision")?),
            };
            Some(library.get(slug_of(input)?, revision))
        },
    )
    .await
}

pub async fn write(ctx: Ctx, call: Call) -> Answer {
    run(
        &ctx,
        &call,
        super::input::object(&call),
        |library, input| {
            let description = input.get("description")?.as_str()?;
            let instructions = input.get("instructions")?.as_str()?;
            let expected = revision_in(input, "expectedRevision")?;
            Some(library.write(slug_of(input)?, description, instructions, expected))
        },
    )
    .await
}

pub async fn save_folder(ctx: Ctx, call: Call) -> Answer {
    run(
        &ctx,
        &call,
        super::input::object(&call),
        |library, input| {
            let source = Path::new(input.get("path")?.as_str()?);
            let expected = revision_in(input, "expectedRevision")?;
            Some(super::agent_skills::source(source).and_then(|copy| library.save(&copy, expected)))
        },
    )
    .await
}

pub async fn remove(ctx: Ctx, call: Call) -> Answer {
    run(
        &ctx,
        &call,
        super::input::object(&call),
        |library, input| Some(library.remove(slug_of(input)?)),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().expect("dir");
        let library = Library::new(dir.path());
        (dir, library)
    }

    fn folder(dir: &Path, text: &str) -> Files {
        let source = dir.join("source");
        std::fs::create_dir_all(source.join("scripts")).expect("folder");
        std::fs::write(source.join(SKILL_FILE), text).expect("skill");
        std::fs::write(source.join("scripts/run.sh"), "echo hi\n").expect("script");
        super::super::agent_skills::source(&source).expect("source")
    }

    fn code<T>(result: R<T>) -> &'static str {
        result.err().map_or("ok", |(code, _)| code)
    }

    #[test]
    fn every_save_is_a_revision_that_stays() {
        let (_dir, library) = library();
        let first = library
            .write(
                "notes",
                " Use when: \"writing\" #1 ",
                "One.\n\n---\nStill one.",
                0,
            )
            .expect("new");
        assert_eq!(first["revision"], 1);
        assert_eq!(first["description"], "Use when: \"writing\" #1");
        assert_eq!(first["instructions"], "One.\n\n---\nStill one.");
        assert_eq!(code(library.write("notes", "Other.", "x", 0)), "CONFLICT");
        library
            .write("notes", "Second.", "Two.", 1)
            .expect("second");
        assert_eq!(code(library.write("notes", "Late.", "x", 1)), "CONFLICT");
        assert_eq!(code(library.write("notes", "Late.", "x", 9)), "CONFLICT");
        assert_eq!(code(library.write("other", "New.", "x", 3)), "NOT_FOUND");

        let old = library.get("notes", Some(1)).expect("first");
        assert_eq!(old["instructions"], "One.\n\n---\nStill one.");
        let now = library.get("notes", None).expect("latest");
        assert_eq!(
            (&now["revision"], &now["instructions"]),
            (&json!(2), &json!("Two."))
        );
        let history: Vec<_> = now["revisions"]
            .as_array()
            .expect("history")
            .iter()
            .collect();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0]["revision"], 2);
        assert!(history[0]["savedAt"].as_u64() > Some(1_700_000_000_000));
        assert_eq!(code(library.get("notes", Some(3))), "NOT_FOUND");
        let listed = library.list().expect("list");
        assert_eq!(listed["skills"][0]["revision"], 2);
        assert_eq!(
            listed["skills"][0]["path"],
            json!(library.folder("notes", 2))
        );

        assert_eq!(
            library.remove("notes").expect("remove"),
            json!({"skills": []})
        );
        assert_eq!(code(library.remove("notes")), "NOT_FOUND");
    }

    #[test]
    fn the_form_keeps_what_it_does_not_show() {
        let (dir, library) = library();
        let text = "---\nname: notes\ndescription: >-\n  Long\n\n  text.\nlicense: MIT\nmetadata:\n  version: 1.10\n---\nOne.";
        library.save(&folder(dir.path(), text), 0).expect("folder");
        let saved = library.write("notes", "Short.", "Two.", 1).expect("write");
        assert_eq!(saved["files"], json!(["SKILL.md", "scripts/run.sh"]));
        let file = library.folder("notes", 2).join(SKILL_FILE);
        assert_eq!(
            std::fs::read_to_string(file).expect("text"),
            "---\nname: notes\ndescription: \"Short.\"\nlicense: MIT\nmetadata:\n  version: 1.10\n---\n\nTwo.\n"
        );
    }

    #[test]
    fn what_is_no_skill_is_not_saved() {
        let (dir, library) = library();
        for (slug, description, instructions) in [
            ("notes", "", "x"),
            ("notes", "x", " \n"),
            ("No Name", "x", "x"),
        ] {
            let saved = library.write(slug, description, instructions, 0);
            assert_eq!(code(saved), "BAD_REQUEST", "{slug}");
        }
        // Its description is there under a key the form does not write.
        let odd = folder(
            dir.path(),
            "---\nname: notes\n\"description\": Odd.\n---\nOne.",
        );
        library.save(&odd, 0).expect("folder");
        assert_eq!(code(library.write("notes", "x", "x", 1)), "BAD_REQUEST");
        assert_eq!(library.latest("notes").expect("latest"), Some(1));
    }

    #[test]
    fn a_copy_is_known_by_its_files_and_a_damaged_revision_keeps_the_history() {
        let (dir, library) = library();
        let mut copy = folder(dir.path(), "---\nname: notes\ndescription: x\n---\nOne.");
        library.save(&copy, 0).expect("first");
        copy.get_mut("scripts/run.sh").expect("script").executable = true;
        assert_eq!(library.revision_of("notes", &copy), None);
        library.save(&copy, 1).expect("second");
        assert_eq!(library.revision_of("notes", &copy), Some(2));

        let file = library.folder("notes", 2).join(SKILL_FILE);
        std::fs::write(file, "no block").expect("damage");
        let damaged = library.get("notes", None).expect("get");
        assert!(damaged["problem"].is_string());
        assert_eq!(damaged["revisions"].as_array().map(Vec::len), Some(2));
        let first = library.get("notes", Some(1)).expect("first");
        assert!(first["problem"].is_null());
    }
}
