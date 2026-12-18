//! Where a daemon is found (host-service's `daemon/manifest.ts` and `ptyDaemonSocketPath`): its
//! manifest at `<app home>/host/<organization>/pty-daemon-manifest.json`, and its socket.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MANIFEST: &str = "pty-daemon-manifest.json";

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

/// One organization's daemon on this machine, as host-service names it.
#[derive(Clone, Debug)]
pub struct Namespace {
    pub organization: String,
    /// `ORGANON_HOME_DIR`, or the default `~/.organon`.
    pub home: PathBuf,
    /// The home is the default one: the socket is then keyed by the organization alone, so a
    /// daemon an earlier version started is still found.
    pub default_home: bool,
    /// `ORGANON_RUN_DIR`: a cloud sandbox's per-boot folder.
    pub run_dir: Option<PathBuf>,
    /// Node's `os.tmpdir()`.
    pub tmp_dir: PathBuf,
}

impl Namespace {
    /// `home_dir` is `ORGANON_HOME_DIR`, `user_home` is `HOME`.
    pub fn new(
        organization: &str,
        home_dir: Option<&str>,
        user_home: &str,
        run_dir: Option<&str>,
        tmp_dir: &Path,
    ) -> Self {
        let default = crate::node_path::join(&[user_home, ".organon"]);
        let home = home_dir.map(str::trim).filter(|dir| !dir.is_empty());
        let resolved =
            home.map(|dir| crate::node_path::resolve(&[dir]).unwrap_or_else(|| dir.to_owned()));
        let real = |dir: &str| fs::canonicalize(dir).unwrap_or_else(|_| PathBuf::from(dir));
        let default_home = resolved
            .as_deref()
            .is_none_or(|dir| dir == default || real(dir) == real(&default));
        // Tests must never reach a real daemon: one that adopts or kills it takes the owner's shells.
        #[cfg(test)]
        assert!(!default_home, "a test must use its own app home");
        Self {
            organization: organization.to_owned(),
            home: PathBuf::from(resolved.unwrap_or(default)),
            default_home,
            run_dir: run_dir.filter(|dir| !dir.is_empty()).map(PathBuf::from),
            tmp_dir: tmp_dir.to_owned(),
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.home.join("host").join(&self.organization)
    }

    fn manifest_path(&self) -> PathBuf {
        self.dir().join(MANIFEST)
    }

    /// Short on purpose: a Unix socket path has 104 bytes on macOS.
    pub fn socket_path(&self) -> PathBuf {
        if let Some(run) = &self.run_dir {
            return run.join("ptyd.sock");
        }
        let key = if self.default_home {
            self.organization.clone()
        } else {
            format!("{}:{}", self.organization, self.home.display())
        };
        let hash = Sha256::digest(key.as_bytes());
        let short: String = hash.iter().take(6).map(|b| format!("{b:02x}")).collect();
        self.tmp_dir.join(format!("organon-ptyd-{short}.sock"))
    }

    /// None when missing or not a manifest. Handoff fields of the wrong type are dropped.
    pub fn read(&self) -> Option<Manifest> {
        let data: Value = serde_json::from_slice(&fs::read(self.manifest_path()).ok()?).ok()?;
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

    pub fn write(&self, manifest: &Manifest) -> std::io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(self.dir())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(self.manifest_path())?;
        file.write_all(serde_json::to_string(manifest)?.as_bytes())
    }

    pub fn remove(&self) {
        let _ = fs::remove_file(self.manifest_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn namespace(home: &str) -> Namespace {
        Namespace::new("org-1", Some(home), "/Users/u", None, Path::new("/tmp"))
    }

    #[test]
    fn a_custom_home_gets_its_own_short_socket() {
        let a = namespace("/work/home");
        assert_eq!(a.socket_path(), namespace("/work/./home/").socket_path());
        assert_ne!(a.socket_path(), namespace("/work/other").socket_path());
        let name = a.socket_path().display().to_string();
        assert!(name.starts_with("/tmp/organon-ptyd-") && name.ends_with(".sock"));
        // Node: sha256("org-1:/work/home").slice(0, 12)
        assert_eq!(name, "/tmp/organon-ptyd-fe1999a9f1ef.sock");
        let run = Namespace::new("o", Some("/w"), "/Users/u", Some("/run"), Path::new("/tmp"));
        assert_eq!(run.socket_path(), PathBuf::from("/run/ptyd.sock"));
    }

    #[test]
    #[should_panic(expected = "its own app home")]
    fn a_test_cannot_name_the_default_home() {
        Namespace::new("o", None, "/Users/u", None, Path::new("/tmp"));
    }

    #[test]
    fn the_manifest_round_trips_and_drops_bad_handoff_fields() {
        let dir = tempfile::tempdir().unwrap();
        let ns = namespace(dir.path().to_str().unwrap());
        assert_eq!(ns.read(), None);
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
        ns.write(&manifest).unwrap();
        assert_eq!(ns.read(), Some(manifest.clone()));
        let path = ns.dir().join(MANIFEST);
        let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw["handoffInProgress"] = "yes".into();
        raw["handoffSuccessorPid"] = 7.into();
        fs::write(&path, raw.to_string()).unwrap();
        let read = ns.read().unwrap();
        assert_eq!(read.handoff_in_progress, None);
        assert_eq!(read.handoff_successor_pid, Some(7));
        fs::write(&path, r#"{"pid":"1"}"#).unwrap();
        assert_eq!(ns.read(), None);
        ns.remove();
        assert!(!path.exists());
    }
}
