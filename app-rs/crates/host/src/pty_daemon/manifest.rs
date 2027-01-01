//! Where a daemon is found (host-service's `daemon/manifest.ts` and `ptyDaemonSocketPath`): its
//! manifest at `<app home>/host/<organization>/pty-daemon-manifest.json`, and its socket.

use organon_host_client::pty_daemon::manifest as shared;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub use shared::Manifest;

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

    pub fn read(&self) -> Option<Manifest> {
        shared::read(&self.dir())
    }

    pub fn write(&self, manifest: &Manifest) -> std::io::Result<()> {
        shared::write(&self.dir(), manifest)
    }

    pub fn remove(&self) {
        shared::remove(&self.dir());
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
}
