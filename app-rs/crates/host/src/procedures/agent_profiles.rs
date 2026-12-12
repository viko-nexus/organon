//! `agentProfiles.*`: agent profiles after OpenBot (phase 19 step 1, D-91). One folder per agent
//! under `~/.organon/agents/<id>/` holds `agent.json`. Only this host answers these; host-service
//! declares them for the typed client and refuses when this host is off.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Answer, Ctx};
use crate::node_path;
use crate::trpc::{Call, Output, procedure_error};

pub(super) const DEFAULT_ID: &str = "default";
// OpenBot's input limits (packages/contracts/src/input-limits.ts, ipc-agents.ts), counted in
// UTF-16 units as zod counts them.
const NAME_MAX: usize = 80;
const TITLE_MAX: usize = 120;
const DESCRIPTION_MAX: usize = 2_000;
const BACKUP_MAX: usize = 8;
const REF_MAX: usize = 200;

/// One writer at a time, so two saves cannot interleave a read and a write.
static WRITE: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn root(ctx: &Ctx) -> Option<PathBuf> {
    ctx.app_home()
        .filter(|dir| node_path::is_absolute(dir))
        .map(|dir| Path::new(&dir).join("agents"))
}

fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn new_id() -> String {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let digest = Sha256::digest(format!("{nanos}:{}:{count}", std::process::id()));
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn text(value: &Value, max: usize) -> Option<Value> {
    let s = value.as_str()?;
    (s.encode_utf16().count() <= max).then(|| Value::String(s.to_owned()))
}

/// A provider, model, account or effort: `null`, or a non-empty string.
fn reference(value: &Value) -> Option<Value> {
    match value {
        Value::Null => Some(Value::Null),
        Value::String(s) if !s.is_empty() && s.encode_utf16().count() <= REF_MAX => {
            Some(value.clone())
        }
        _ => None,
    }
}

fn backup_models(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    let object = value.as_object()?;
    let automatic = object.get("automatic")?.as_bool()?;
    let order = object.get("order")?.as_array()?;
    if order.len() > BACKUP_MAX {
        return None;
    }
    let mut entries = Vec::with_capacity(order.len());
    for entry in order {
        let entry = entry.as_object()?;
        let mut out = Map::new();
        for key in ["provider", "model"] {
            let v = reference(entry.get(key)?).filter(|v| !v.is_null())?;
            out.insert(key.into(), v);
        }
        for key in ["accountId", "effort"] {
            out.insert(
                key.into(),
                reference(entry.get(key).unwrap_or(&Value::Null))?,
            );
        }
        entries.push(Value::Object(out));
    }
    Some(json!({ "automatic": automatic, "order": entries }))
}

/// The profile fields present in `input`, checked as the zod schema does; unknown keys are
/// dropped as zod drops them. `None` when one field is refused.
fn fields(input: &Map<String, Value>) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for (key, value) in input {
        let checked = match key.as_str() {
            "name" => text(value, NAME_MAX)
                .filter(|v| v.as_str().is_some_and(|s| !crate::js::trim(s).is_empty())),
            "title" => text(value, TITLE_MAX),
            "description" => text(value, DESCRIPTION_MAX),
            "provider" | "model" | "effort" | "accountId" => reference(value),
            "backupModels" => backup_models(value),
            "access" => value
                .as_str()
                .filter(|s| matches!(*s, "full" | "workspace"))
                .map(|_| value.clone()),
            "busyMessageMode" => value
                .as_str()
                .filter(|s| matches!(*s, "steer" | "queue"))
                .map(|_| value.clone()),
            _ => continue,
        };
        out.insert(key.clone(), checked?);
    }
    Some(out)
}

fn blank(id: &str, name: &str, now: i64) -> Map<String, Value> {
    json!({
        "id": id, "name": name, "title": "", "description": "",
        "provider": null, "model": null, "effort": null, "accountId": null,
        "backupModels": null, "access": "full", "busyMessageMode": "steer",
        "createdAt": now, "updatedAt": now,
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn default_agent() -> Map<String, Value> {
    blank(DEFAULT_ID, "Default", 0)
}

fn file(root: &Path, id: &str) -> PathBuf {
    root.join(id).join("agent.json")
}

#[derive(Debug, PartialEq)]
enum Read {
    Missing,
    Broken,
    Found(Map<String, Value>),
}

fn read(root: &Path, id: &str) -> Read {
    match std::fs::read(file(root, id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Missing,
        Err(_) => Read::Broken,
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) if map.get("id").and_then(Value::as_str) == Some(id) => {
                Read::Found(map)
            }
            _ => Read::Broken,
        },
    }
}

fn write(root: &Path, agent: &Map<String, Value>) -> Result<(), ()> {
    let id = agent.get("id").and_then(Value::as_str).ok_or(())?;
    let mut text = serde_json::to_string_pretty(agent).map_err(|_| ())?;
    text.push('\n');
    super::claude_roles::write_text_atomic(&file(root, id).to_string_lossy(), &text)
}

/// Every agent, the default first, then by creation; folders whose `agent.json` cannot be read
/// are named in `broken`, never rewritten.
fn list_all(root: &Path) -> Result<Value, ()> {
    let mut agents = Vec::new();
    let mut broken = Vec::new();
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(()),
    };
    if let Some(entries) = entries {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_id(&name) || !entry.path().is_dir() {
                continue;
            }
            match read(root, &name) {
                Read::Found(agent) => agents.push(agent),
                Read::Broken => broken.push(name),
                Read::Missing => {}
            }
        }
    }
    if !agents
        .iter()
        .any(|a| a.get("id").and_then(Value::as_str) == Some(DEFAULT_ID))
        && !broken.iter().any(|b| b == DEFAULT_ID)
    {
        agents.push(default_agent());
    }
    let key = |a: &Map<String, Value>| {
        let id = a
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let created = a
            .get("createdAt")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        (id != DEFAULT_ID, created, id)
    };
    agents.sort_by_key(key);
    broken.sort();
    Ok(json!({ "agents": agents, "broken": broken }))
}

/// `None`: the original answers (input refused); `Err`: the file could not be written.
type Done = Option<Result<Outcome, ()>>;

enum Outcome {
    Value(Value),
    Refused(&'static str, String),
}

fn create(root: &Path, input: &Map<String, Value>, now: i64) -> Done {
    let fields = fields(input)?;
    let name = fields.get("name")?.as_str()?.to_owned();
    let _guard = WRITE.lock().ok()?;
    let mut id = new_id();
    while root.join(&id).exists() {
        id = new_id();
    }
    let mut agent = blank(&id, &name, now);
    agent.extend(fields);
    Some(write(root, &agent).map(|()| Outcome::Value(Value::Object(agent))))
}

fn update(root: &Path, input: &Map<String, Value>, now: i64) -> Done {
    let id = input.get("id")?.as_str().filter(|id| is_id(id))?.to_owned();
    let mut patch = input.clone();
    patch.remove("id");
    let patch = fields(&patch)?;
    let _guard = WRITE.lock().ok()?;
    let mut agent = match read(root, &id) {
        Read::Found(agent) => agent,
        Read::Missing if id == DEFAULT_ID => blank(DEFAULT_ID, "Default", now),
        Read::Missing => return Some(Ok(Outcome::Refused("NOT_FOUND", format!("No agent {id}")))),
        Read::Broken => return Some(Ok(broken(&id))),
    };
    agent.extend(patch);
    agent.insert("updatedAt".into(), json!(now));
    Some(write(root, &agent).map(|()| Outcome::Value(Value::Object(agent))))
}

fn broken(id: &str) -> Outcome {
    Outcome::Refused(
        "CONFLICT",
        format!("The agent.json of {id} cannot be read; fix or delete that file by hand"),
    )
}

fn delete(root: &Path, input: &Map<String, Value>) -> Done {
    let id = input.get("id")?.as_str().filter(|id| is_id(id))?.to_owned();
    if id == DEFAULT_ID {
        return Some(Ok(Outcome::Refused(
            "BAD_REQUEST",
            "The default agent cannot be deleted".into(),
        )));
    }
    let _guard = WRITE.lock().ok()?;
    if read(root, &id) == Read::Missing {
        return Some(Ok(Outcome::Refused("NOT_FOUND", format!("No agent {id}"))));
    }
    Some(
        std::fs::remove_dir_all(root.join(&id))
            .map(|()| Outcome::Value(json!({ "id": id })))
            .map_err(|_| ()),
    )
}

/// The default agent's backup order, copied once from the renderer's fallback list: a default
/// that was saved already is returned as it is.
fn seed_default(root: &Path, input: &Map<String, Value>, now: i64) -> Done {
    let backups = backup_models(input.get("backupModels")?)?;
    let _guard = WRITE.lock().ok()?;
    match read(root, DEFAULT_ID) {
        Read::Found(agent) => Some(Ok(Outcome::Value(Value::Object(agent)))),
        Read::Broken => Some(Ok(broken(DEFAULT_ID))),
        Read::Missing => {
            let mut agent = blank(DEFAULT_ID, "Default", now);
            agent.insert("backupModels".into(), backups);
            Some(write(root, &agent).map(|()| Outcome::Value(Value::Object(agent))))
        }
    }
}

fn answer(outcome: Done, path: &str) -> Answer {
    match outcome {
        None => Answer::Original,
        Some(Err(())) => {
            let (shape, meta) =
                procedure_error("INTERNAL_SERVER_ERROR", "Could not save the agent", path);
            Answer::Error(shape, meta)
        }
        Some(Ok(Outcome::Value(v))) => Answer::Value(Output::json(v)),
        Some(Ok(Outcome::Refused(code, message))) => {
            let (shape, meta) = procedure_error(code, &message, path);
            Answer::Error(shape, meta)
        }
    }
}

/// Runs `job` on the agents folder off the async threads; the original answers when this host
/// has no absolute home folder or the input is refused.
async fn run(ctx: Ctx, call: Call, job: fn(&Path, &Map<String, Value>, i64) -> Done) -> Answer {
    let (Some(root), Some(input)) = (root(&ctx), super::input::object(&call)) else {
        return Answer::Original;
    };
    let now = super::agent_configs::now_ms();
    let outcome = tokio::task::spawn_blocking(move || job(&root, &input, now))
        .await
        .unwrap_or(Some(Err(())));
    answer(outcome, &call.path)
}

pub async fn list(ctx: Ctx) -> Answer {
    let Some(root) = root(&ctx) else {
        return Answer::Original;
    };
    let listed = tokio::task::spawn_blocking(move || list_all(&root))
        .await
        .unwrap_or(Err(()));
    match listed {
        Ok(v) => Answer::Value(Output::json(v)),
        Err(()) => {
            let (shape, meta) = procedure_error(
                "INTERNAL_SERVER_ERROR",
                "Could not read the agents folder",
                "agentProfiles.list",
            );
            Answer::Error(shape, meta)
        }
    }
}

pub async fn get(ctx: Ctx, call: Call) -> Answer {
    run(ctx, call, |root, input, _| {
        let id = input.get("id")?.as_str().filter(|id| is_id(id))?;
        Some(Ok(match read(root, id) {
            Read::Found(agent) => Outcome::Value(Value::Object(agent)),
            Read::Missing if id == DEFAULT_ID => Outcome::Value(Value::Object(default_agent())),
            Read::Missing => Outcome::Refused("NOT_FOUND", format!("No agent {id}")),
            Read::Broken => broken(id),
        }))
    })
    .await
}

pub async fn create_agent(ctx: Ctx, call: Call) -> Answer {
    run(ctx, call, create).await
}

pub async fn update_agent(ctx: Ctx, call: Call) -> Answer {
    run(ctx, call, update).await
}

pub async fn delete_agent(ctx: Ctx, call: Call) -> Answer {
    run(ctx, call, |root, input, _| delete(root, input)).await
}

pub async fn seed(ctx: Ctx, call: Call) -> Answer {
    run(ctx, call, seed_default).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn value(outcome: Done) -> Value {
        match outcome {
            Some(Ok(Outcome::Value(v))) => v,
            _ => panic!("not a value"),
        }
    }

    fn refused(outcome: Done) -> &'static str {
        match outcome {
            Some(Ok(Outcome::Refused(code, _))) => code,
            _ => panic!("not refused"),
        }
    }

    #[test]
    fn an_empty_folder_lists_the_default_agent() {
        let dir = tempfile::tempdir().expect("dir");
        let listed = list_all(dir.path()).expect("list");
        assert_eq!(listed["agents"][0]["id"], "default");
        assert_eq!(listed["agents"].as_array().map(Vec::len), Some(1));
        // Reading writes nothing.
        assert!(!dir.path().join("default").exists());
    }

    #[test]
    fn an_agent_is_created_updated_and_deleted() {
        let dir = tempfile::tempdir().expect("dir");
        let made = value(create(
            dir.path(),
            &input(json!({ "name": "Coder", "title": "Writes code" })),
            5,
        ));
        let id = made["id"].as_str().expect("id").to_owned();
        assert_eq!(made["access"], "full");
        assert_eq!(made["createdAt"], 5);

        let order =
            json!({ "automatic": true, "order": [{ "provider": "codex", "model": "gpt-5" }] });
        let changed = value(update(
            dir.path(),
            &input(json!({ "id": id, "backupModels": order, "extra": 1 })),
            9,
        ));
        assert_eq!(
            changed["backupModels"]["order"][0]["accountId"],
            Value::Null
        );
        assert_eq!(changed["title"], "Writes code");
        assert_eq!(changed["updatedAt"], 9);
        assert!(changed.get("extra").is_none());

        let listed = list_all(dir.path()).expect("list");
        assert_eq!(listed["agents"][1]["id"], id.as_str());

        value(delete(dir.path(), &input(json!({ "id": id }))));
        assert!(!dir.path().join(&id).exists());
        assert_eq!(
            refused(delete(dir.path(), &input(json!({ "id": id })))),
            "NOT_FOUND"
        );
        assert_eq!(
            refused(delete(dir.path(), &input(json!({ "id": "default" })))),
            "BAD_REQUEST"
        );
    }

    #[test]
    fn input_past_the_limits_goes_to_the_original() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(create(dir.path(), &input(json!({ "name": "x".repeat(81) })), 0).is_none());
        assert!(create(dir.path(), &input(json!({ "name": "  " })), 0).is_none());
        let nine = vec![json!({ "provider": "p", "model": "m" }); 9];
        let order = json!({ "automatic": false, "order": nine });
        assert!(
            create(
                dir.path(),
                &input(json!({ "name": "a", "backupModels": order })),
                0
            )
            .is_none()
        );
        assert!(
            create(
                dir.path(),
                &input(json!({ "name": "a", "access": "root" })),
                0
            )
            .is_none()
        );
        assert!(update(dir.path(), &input(json!({ "id": "../x" })), 0).is_none());
    }

    #[test]
    fn the_default_is_seeded_once() {
        let dir = tempfile::tempdir().expect("dir");
        let first =
            json!({ "automatic": true, "order": [{ "provider": "claude", "model": "opus" }] });
        let second = json!({ "automatic": false, "order": [] });
        let seeded = value(seed_default(
            dir.path(),
            &input(json!({ "backupModels": first })),
            1,
        ));
        assert_eq!(seeded["backupModels"]["automatic"], true);
        let again = value(seed_default(
            dir.path(),
            &input(json!({ "backupModels": second })),
            2,
        ));
        assert_eq!(again["backupModels"]["automatic"], true);
    }

    #[test]
    fn an_agents_path_that_is_not_a_folder_is_an_error() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(dir.path().join("agents"), "").expect("write");
        assert!(list_all(&dir.path().join("agents")).is_err());
    }

    #[test]
    fn a_broken_file_is_reported_and_never_overwritten() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::create_dir_all(dir.path().join("default")).expect("mkdir");
        std::fs::write(dir.path().join("default/agent.json"), "{ not json").expect("write");
        let listed = list_all(dir.path()).expect("list");
        assert_eq!(listed["broken"], json!(["default"]));
        assert_eq!(listed["agents"], json!([]));
        assert_eq!(
            refused(update(
                dir.path(),
                &input(json!({ "id": "default", "title": "t" })),
                1
            )),
            "CONFLICT"
        );
        let backups = json!({ "automatic": true, "order": [] });
        assert_eq!(
            refused(seed_default(
                dir.path(),
                &input(json!({ "backupModels": backups })),
                1
            )),
            "CONFLICT"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("default/agent.json")).expect("read"),
            "{ not json"
        );
    }
}
