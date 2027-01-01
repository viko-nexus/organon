//! The daemon's manifest at `<app home>/host/<organization>/pty-daemon-manifest.json`
//! (host-service's `daemon/manifest.ts`), which the host writes and `organon stop --terminals`
//! reads.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

pub const MANIFEST: &str = "pty-daemon-manifest.json";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub pid: i64,
    pub socket_path: String,
    pub protocol_versions: Vec<Value>,
    pub started_at: i64,
    pub organization_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_in_progress: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_snapshot_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_successor_pid: Option<i64>,
}

/// None when missing or not a manifest. Handoff fields of the wrong type are dropped.
pub fn read(dir: &Path) -> Option<Manifest> {
    let data: Value = serde_json::from_slice(&fs::read(dir.join(MANIFEST)).ok()?).ok()?;
    if !data["pid"].is_number()
        || !data["socketPath"].is_string()
        || !data["protocolVersions"].is_array()
        || !data["startedAt"].is_number()
        || !data["organizationId"].is_string()
    {
        return None;
    }
    let whole = |v: &Value| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64));
    Some(Manifest {
        pid: data["pid"].as_i64().unwrap_or(0),
        socket_path: data["socketPath"].as_str()?.to_owned(),
        protocol_versions: data["protocolVersions"].as_array()?.clone(),
        started_at: whole(&data["startedAt"])?,
        organization_id: data["organizationId"].as_str()?.to_owned(),
        handoff_in_progress: data["handoffInProgress"].as_bool(),
        handoff_snapshot_path: data["handoffSnapshotPath"].as_str().map(str::to_owned),
        handoff_successor_pid: data["handoffSuccessorPid"].as_i64(),
    })
}

pub fn write(dir: &Path, manifest: &Manifest) -> std::io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(dir.join(MANIFEST))?;
    file.write_all(serde_json::to_string(manifest)?.as_bytes())
}

pub fn remove(dir: &Path) {
    let _ = fs::remove_file(dir.join(MANIFEST));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_round_trips_and_drops_bad_handoff_fields() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("host").join("org-1");
        assert_eq!(read(&dir), None);
        let manifest = Manifest {
            pid: 42,
            socket_path: "/tmp/s.sock".into(),
            protocol_versions: vec![2.into()],
            started_at: 1_700_000_000_000,
            organization_id: "org-1".into(),
            handoff_in_progress: None,
            handoff_snapshot_path: None,
            handoff_successor_pid: None,
        };
        write(&dir, &manifest).unwrap();
        assert_eq!(read(&dir), Some(manifest.clone()));
        let path = dir.join(MANIFEST);
        let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw["handoffInProgress"] = "yes".into();
        raw["handoffSuccessorPid"] = 7.into();
        fs::write(&path, raw.to_string()).unwrap();
        let got = read(&dir).unwrap();
        assert_eq!(got.handoff_in_progress, None);
        assert_eq!(got.handoff_successor_pid, Some(7));
        fs::write(&path, r#"{"pid":"1"}"#).unwrap();
        assert_eq!(read(&dir), None);
        remove(&dir);
        assert!(!path.exists());
    }
}
