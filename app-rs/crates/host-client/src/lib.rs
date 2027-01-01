//! What every client of a local Organon host needs (phase 30): the host manifest, this
//! machine's host id, the host target a command talks to, and the tRPC call itself. Shared by the
//! `organon` CLI and the host, which writes the manifest.

pub mod host_id;
pub mod manifest;
pub mod pty_daemon;
pub mod target;
pub mod trpc;

use std::path::PathBuf;

/// An HTTP client that never goes through a proxy: every call carries a bearer, to the local API
/// or a host, and `HTTP(S)_PROXY` must not see it.
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        // Only TLS setup fails here, as `reqwest::Client::new()` also panics on it.
        .expect("the HTTP client builds")
}

/// `CLIError` (cli-framework errors.ts): a message, an optional hint, and data printed to stdout
/// under `--json` before the error is reported.
#[derive(Debug, Clone, PartialEq)]
pub struct CliError {
    pub message: String,
    pub hint: Option<String>,
    pub data: Option<serde_json::Value>,
}

impl CliError {
    pub fn new(message: impl Into<String>, hint: Option<&str>) -> Self {
        Self {
            message: message.into(),
            hint: hint.map(str::to_owned),
            data: None,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}

/// `resolveAppHomeDir` (agent-setup paths.ts): `ORGANON_HOME_DIR` trimmed, else `$HOME/.organon`.
pub fn app_home(get: impl Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(dir) = get("ORGANON_HOME_DIR")
        .map(|dir| dir.trim().to_owned())
        .filter(|dir| !dir.is_empty())
    {
        return PathBuf::from(dir);
    }
    PathBuf::from(
        get("HOME")
            .filter(|home| !home.is_empty())
            .unwrap_or_default(),
    )
    .join(".organon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_home_follows_the_override_then_home() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert_eq!(
            app_home(env(&[("ORGANON_HOME_DIR", " /x/home "), ("HOME", "/u")])),
            PathBuf::from("/x/home")
        );
        assert_eq!(
            app_home(env(&[("ORGANON_HOME_DIR", "  "), ("HOME", "/u")])),
            PathBuf::from("/u/.organon")
        );
    }
}
