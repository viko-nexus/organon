//! Which git to run. On macOS `/usr/bin/git` is a shim that asks `xcrun` for the developer
//! tools' git on every call, about 17 ms each on this Mac. When `PATH` leads to that shim, the
//! git it would run is looked up once and run directly: the same binary, the same output.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static GIT: LazyLock<PathBuf> = LazyLock::new(|| resolve(std::env::var_os("PATH").as_deref()));

/// The git binary every git call in the host runs.
pub fn path() -> &'static Path {
    &GIT
}

fn first_on_path(path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .map(|dir| dir.join("git"))
        .find(|candidate| candidate.is_file())
}

fn resolve(path: Option<&std::ffi::OsStr>) -> PathBuf {
    let Some(found) = first_on_path(path) else {
        return PathBuf::from("git");
    };
    if cfg!(target_os = "macos") && found == Path::new("/usr/bin/git") {
        let real = std::process::Command::new("/usr/bin/xcrun")
            .args(["--find", "git"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
            .filter(|p| p.is_file());
        if let Some(real) = real {
            return real;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_earlier_on_path_is_used_as_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let git = dir.path().join("git");
        std::fs::write(&git, "").expect("write");
        let path = std::env::join_paths([dir.path(), Path::new("/usr/bin")]).expect("join");
        assert_eq!(resolve(Some(&path)), git);
        assert_eq!(resolve(None), PathBuf::from("git"));
    }
}
