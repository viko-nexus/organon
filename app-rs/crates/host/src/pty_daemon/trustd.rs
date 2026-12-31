//! Whether this process reaches macOS's `trustd` (`pty-daemon/src/trustd-probe.ts`). Without it,
//! `gh` and other Go tools fail TLS with `OSStatus -26276`. `security verify-cert` on a
//! certificate from the system bundle uses the platform verifier, so it tells. Anything
//! inconclusive counts as healthy: a wrong "degraded" would end every shell.

use std::time::Duration;

const BUNDLE: &str = "/etc/ssl/cert.pem";
const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";
const TIMEOUT: Duration = Duration::from_secs(3);

fn inconclusive(detail: &str) -> bool {
    eprintln!("[trustd-probe] inconclusive, failing open as healthy: {detail}");
    true
}

pub async fn healthy() -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    let bundle = match tokio::fs::read_to_string(BUNDLE).await {
        Ok(bundle) => bundle,
        Err(error) => return inconclusive(&error.to_string()),
    };
    let Some(begin) = bundle.find(BEGIN) else {
        return inconclusive("no certificate found in system CA bundle");
    };
    let Some(end) = bundle[begin..].find(END).map(|at| begin + at + END.len()) else {
        return inconclusive("no certificate found in system CA bundle");
    };
    let dir = match tempfile::Builder::new().prefix("organon-trustd-").tempdir() {
        Ok(dir) => dir,
        Err(error) => return inconclusive(&error.to_string()),
    };
    let cert = dir.path().join("probe.pem");
    if let Err(error) = std::fs::write(&cert, format!("{}\n", &bundle[begin..end])) {
        return inconclusive(&error.to_string());
    }
    // Under the daemon's spawn lock, so the child cannot inherit a PTY master opened meanwhile.
    let child = {
        let _spawn = super::server::spawn_lock();
        tokio::process::Command::new("security")
            .args(["verify-cert", "-c"])
            .arg(&cert)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
    };
    let mut child = match child {
        Ok(child) => child,
        Err(error) => return inconclusive(&format!("security did not run cleanly: {error}")),
    };
    match tokio::time::timeout(TIMEOUT, child.wait()).await {
        Ok(Ok(status)) => match status.code() {
            Some(code) => code == 0,
            None => inconclusive("security was killed by a signal"),
        },
        Ok(Err(error)) => inconclusive(&format!("security did not run cleanly: {error}")),
        Err(_) => inconclusive("security did not run cleanly: timed out"),
    }
}
