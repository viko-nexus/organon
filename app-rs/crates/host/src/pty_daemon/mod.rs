//! The pty daemon's client and keeper, ported from host-service (phase 13, 6-4d-1). The daemon
//! keeps the shells alive across host restarts. `server` is the daemon itself, the Rust port of
//! the Node daemon (phase 28), which the supervisor starts from this host's own binary.

pub mod client;
pub mod framing;
pub mod manifest;
pub mod probe;
pub mod process_tree;
pub mod server;
pub mod supervisor;
mod trustd;

#[cfg(test)]
pub(crate) mod tests;

use std::sync::LazyLock;

/// The only protocol the daemon speaks (`CURRENT_PROTOCOL_VERSION`).
pub const PROTOCOL: u64 = 2;

/// The bundled daemon's version, from its `package.json` as host-service reads it.
pub fn expected_version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let package: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../app/packages/pty-daemon/package.json"
        ))
        .unwrap_or_default();
        package["version"].as_str().unwrap_or("0.0.0").to_owned()
    });
    &VERSION
}

fn semver(text: &str) -> Option<(u64, u64, u64, bool)> {
    let text = text.trim().trim_start_matches(['v', '=']);
    let text = text.split_once('+').map_or(text, |(version, _)| version);
    let (core, pre) = text
        .split_once('-')
        .map_or((text, None), |(c, p)| (c, Some(p)));
    let mut parts = core.split('.');
    let mut part = || -> Option<u64> {
        let digits = parts.next()?;
        (!digits.is_empty() && (digits == "0" || !digits.starts_with('0'))).then_some(())?;
        digits.parse().ok()
    };
    let version = (part()?, part()?, part()?);
    (parts.next().is_none() && pre.is_none_or(|p| !p.is_empty())).then_some((
        version.0,
        version.1,
        version.2,
        pre.is_some(),
    ))
}

/// `!semver.satisfies(running, ">=expected")`: a prerelease or a version that does not parse is
/// pending too. An unknown version (no answer) is not.
pub fn is_update_pending(running: Option<&str>) -> bool {
    let Some(running) = running else { return false };
    let Some(expected) = semver(expected_version()) else {
        return false;
    };
    match semver(running) {
        Some((a, b, c, false)) => (a, b, c) < (expected.0, expected.1, expected.2),
        _ => true,
    }
}
