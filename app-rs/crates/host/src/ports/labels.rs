//! A checkout's port labels: `.organon/ports.json` (port-scanner `static-ports.ts`), read through
//! a cache per workspace that a change of the file's mtime or size clears (host-service
//! `ports/static-ports.ts`).

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PORTS_FILE_NAME: &str = "ports.json";
/// `PROJECT_CONFIG_DIR` (shared/project-config/constants.ts).
const CONFIG_DIR: &str = ".organon";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticPortLabel {
    pub port: u16,
    pub label: String,
}

fn entry(value: &Value, index: usize) -> Result<StaticPortLabel, String> {
    let Some(object) = value.as_object() else {
        return Err(format!("ports[{index}] must be an object"));
    };
    let Some(port) = object.get("port") else {
        return Err(format!("ports[{index}] is missing required field 'port'"));
    };
    let Some(label) = object.get("label") else {
        return Err(format!("ports[{index}] is missing required field 'label'"));
    };
    // `Number.isInteger`: 3000.0 counts, 3000.5 does not.
    let port = match port.as_f64() {
        Some(n) if n.fract() == 0.0 && n.is_finite() => n,
        _ => return Err(format!("ports[{index}].port must be an integer")),
    };
    if !(1.0..=65535.0).contains(&port) {
        return Err(format!("ports[{index}].port must be between 1 and 65535"));
    }
    let Some(label) = label.as_str() else {
        return Err(format!("ports[{index}].label must be a string"));
    };
    if label.trim().is_empty() {
        return Err(format!("ports[{index}].label cannot be empty"));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(StaticPortLabel {
        port: port as u16,
        label: label.trim().to_owned(),
    })
}

/// `parseStaticPortsConfig`.
pub fn parse_static_ports_config(content: &str) -> Result<Vec<StaticPortLabel>, String> {
    let parsed: Value = serde_json::from_str(content)
        .map_err(|error| format!("Invalid JSON in ports.json: {error}"))?;
    // `typeof [] === "object"`: an array passes here and has no `ports`.
    let ports = match &parsed {
        Value::Object(object) => object.get("ports"),
        Value::Array(_) => None,
        _ => return Err("ports.json must contain a JSON object".into()),
    };
    let Some(ports) = ports else {
        return Err("ports.json is missing required field 'ports'".into());
    };
    let Some(ports) = ports.as_array() else {
        return Err("'ports' field must be an array".into());
    };
    let mut labels: Vec<StaticPortLabel> = Vec::new();
    for (index, value) in ports.iter().enumerate() {
        let label = entry(value, index)?;
        if labels.iter().any(|l| l.port == label.port) {
            return Err(format!("ports[{index}].port duplicates an earlier entry"));
        }
        labels.push(label);
    }
    Ok(labels)
}

fn ports_path(worktree: &Path) -> PathBuf {
    worktree.join(CONFIG_DIR).join(PORTS_FILE_NAME)
}

/// `mtimeMs:size`, or none when the file is missing or cannot be read.
fn signature(worktree: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(ports_path(worktree)).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The labels, or none when the file is missing or malformed: a hint, not a validator.
fn load(worktree: &Path) -> Option<HashMap<u16, String>> {
    let content = std::fs::read_to_string(ports_path(worktree)).ok()?;
    let labels = parse_static_ports_config(&content).ok()?;
    Some(labels.into_iter().map(|l| (l.port, l.label)).collect())
}

struct Cached {
    labels: Option<HashMap<u16, String>>,
    signature: Option<(std::time::SystemTime, u64)>,
    worktree: PathBuf,
}

/// `getLabelsForWorkspace` and its cache. A workspace whose root is not known yet is not
/// cached, since workspace hydration can race the first read.
#[derive(Default)]
pub struct Labels {
    cache: Mutex<HashMap<String, Cached>>,
}

impl Labels {
    pub fn for_workspace(
        &self,
        workspace: &str,
        resolve_worktree: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Option<HashMap<u16, String>> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.get_mut(workspace) {
            let now = signature(&cached.worktree);
            if now != cached.signature {
                cached.labels = load(&cached.worktree);
                cached.signature = signature(&cached.worktree);
            }
            return cached.labels.clone();
        }
        let worktree = resolve_worktree(workspace)?;
        let labels = load(&worktree);
        let signature = signature(&worktree);
        cache.insert(
            workspace.to_owned(),
            Cached {
                labels: labels.clone(),
                signature,
                worktree,
            },
        );
        labels
    }

    /// `invalidateLabelCache`.
    pub fn invalidate(&self, workspace: Option<&str>) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        match workspace {
            Some(id) => {
                cache.remove(id);
            }
            None => cache.clear(),
        }
    }
}
