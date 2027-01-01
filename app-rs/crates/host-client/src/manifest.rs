//! The host manifest, `<app home>/host/<organization>/manifest.json`: the CLI's routing table and
//! what the desktop adopts (desktop `main/lib/host-service-manifest.ts`, the CLI's
//! `lib/host/manifest.ts`). The host writes and claims it; the CLI reads it, and writes it for a
//! host `organon start` spawned.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// `HostServiceManifest`, in the original's field order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub pid: u32,
    pub endpoint: String,
    pub auth_token: String,
    pub started_at: i64,
    pub organization_id: String,
}

/// `manifestDir`: `<app home>/host/<organization>`.
pub fn dir(app_home: &Path, organization_id: &str) -> PathBuf {
    app_home.join("host").join(organization_id)
}

fn file(dir: &Path) -> PathBuf {
    dir.join("manifest.json")
}

/// `readManifest`: `None` unless `pid` and `startedAt` are numbers and the rest strings.
pub fn read(dir: &Path) -> Option<Manifest> {
    let raw = std::fs::read(file(dir)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let number = |key: &str| value.get(key).is_some_and(serde_json::Value::is_number);
    let string = |key: &str| value.get(key).is_some_and(serde_json::Value::is_string);
    if !number("pid")
        || !number("startedAt")
        || !["endpoint", "authToken", "organizationId"]
            .into_iter()
            .all(string)
    {
        return None;
    }
    Some(Manifest {
        pid: u32::try_from(value["pid"].as_f64()? as i64).ok()?,
        endpoint: value["endpoint"].as_str()?.to_owned(),
        auth_token: value["authToken"].as_str()?.to_owned(),
        started_at: value["startedAt"].as_f64()? as i64,
        organization_id: value["organizationId"].as_str()?.to_owned(),
    })
}

/// `writeManifest`: the folder with mode 0700 when missing, the file 0600 through a temp file
/// and a rename, so a reader never sees half of it.
pub fn write(dir: &Path, manifest: &Manifest) -> std::io::Result<()> {
    if !dir.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let target = file(dir);
    let temp = dir.join(format!("manifest.json.{}.tmp", std::process::id()));
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)?;
    out.write_all(&serde_json::to_vec(manifest)?)?;
    drop(out);
    std::fs::rename(&temp, &target)
}

/// `removeManifestIfOwnedBy`: removes it only while it still names `pid`.
pub fn remove_if_owned_by(dir: &Path, pid: u32) {
    if read(dir).is_some_and(|held| held.pid == pid) {
        let _ = std::fs::remove_file(file(dir));
    }
}

/// `isProcessAlive` (`process.kill(pid, 0)`): false for pid 0 and for a pid this user may not
/// signal, as Node throws on `EPERM` too.
pub fn is_process_alive(pid: u32) -> bool {
    i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn ours(endpoint: &str) -> Manifest {
        Manifest {
            pid: std::process::id(),
            endpoint: endpoint.into(),
            auth_token: "fake-secret".into(),
            started_at: 1_766_000_000_000,
            organization_id: "org-1".into(),
        }
    }

    #[test]
    fn written_as_the_desktop_and_the_cli_read_it() {
        let root = tempfile::tempdir().unwrap();
        let dir = dir(root.path(), "org-1");
        write(&dir, &ours("http://127.0.0.1:4890")).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("manifest.json")), 0o600);
        let text = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
        assert!(
            text.starts_with(r#"{"pid":"#)
                && text.contains(r#""endpoint":"http://127.0.0.1:4890","authToken":"fake-secret","startedAt":1766000000000,"organizationId":"org-1"}"#),
            "{text}"
        );
        assert_eq!(read(&dir), Some(ours("http://127.0.0.1:4890")));
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no temp file left"
        );
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"pid":"1","endpoint":"e","authToken":"t","startedAt":1,"organizationId":"o"}"#,
        )
        .unwrap();
        assert_eq!(read(&dir), None, "a pid that is not a number");
    }

    #[test]
    fn reads_the_pretty_file_the_ts_cli_writes_and_removes_only_its_own() {
        let root = tempfile::tempdir().unwrap();
        let dir = dir(root.path(), "org-1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            "{\n  \"pid\": 42,\n  \"endpoint\": \"http://127.0.0.1:1\",\n  \"authToken\": \"t\",\n  \"startedAt\": 5,\n  \"organizationId\": \"org-1\"\n}",
        )
        .unwrap();
        assert_eq!(read(&dir).map(|m| m.pid), Some(42));
        remove_if_owned_by(&dir, 43);
        assert!(read(&dir).is_some());
        remove_if_owned_by(&dir, 42);
        assert!(read(&dir).is_none());
    }

    #[test]
    fn liveness_as_node_reports_it() {
        assert!(is_process_alive(std::process::id()));
        assert!(!is_process_alive(0));
        assert!(!is_process_alive(4_000_000));
    }
}
