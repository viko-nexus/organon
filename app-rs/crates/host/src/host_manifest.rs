//! The host manifest, `<HOST_MANIFEST_DIR>/manifest.json`: the CLI's routing table and what the
//! desktop adopts (desktop `main/lib/host-service-manifest.ts`, the CLI's `lib/host/manifest.ts`).
//! With `next_host_manifest` (7-8c-1) this host writes and claims it as the desktop's
//! host-service entry does (`claimManifest`), with its own pid and port.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// `MANIFEST_RECLAIM_INTERVAL_MS`.
const RECLAIM_EVERY: Duration = Duration::from_secs(15);
/// `MANIFEST_HOLDER_PROBE_TIMEOUT_MS`.
const HOLDER_PROBE: Duration = Duration::from_millis(2_500);
/// `pollHealthCheck`'s wait between tries.
const PROBE_INTERVAL: Duration = Duration::from_millis(250);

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

/// `pollHealthCheck`: a `health.check` that answers 2xx within `limit`.
async fn healthy(client: &reqwest::Client, endpoint: &str, secret: &str, limit: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + limit;
    while tokio::time::Instant::now() < deadline {
        let sent = client
            .get(format!("{endpoint}/trpc/health.check"))
            .bearer_auth(secret)
            .timeout(Duration::from_secs(2))
            .send()
            .await;
        if sent.is_ok_and(|response| response.status().is_success()) {
            return true;
        }
        tokio::time::sleep(PROBE_INTERVAL).await;
    }
    false
}

/// `claimManifest` once: yields to a live, healthy holder (`shouldYieldManifest`), else writes.
pub async fn claim(
    dir: &Path,
    manifest: &Manifest,
    client: &reqwest::Client,
    alive: impl Fn(u32) -> bool,
) -> bool {
    if let Some(held) = read(dir).filter(|held| held.pid != manifest.pid)
        && alive(held.pid)
        && healthy(client, &held.endpoint, &held.auth_token, HOLDER_PROBE).await
    {
        eprintln!(
            "[host-service] manifest for {} held by live pid {} at {}; not claiming",
            manifest.organization_id, held.pid, held.endpoint
        );
        return false;
    }
    match write(dir, manifest) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("[host-service] Failed to write manifest: {error}");
            false
        }
    }
}

/// Claims at start, then again every 15 s while another pid holds it, as a holder that quits or
/// dies must not leave the CLI with no live host.
pub async fn keep_claimed(dir: PathBuf, manifest: Manifest, client: reqwest::Client) {
    let alive = |pid: u32| crate::pty_daemon::process_tree::is_alive(pid as i32);
    claim(&dir, &manifest, &client, alive).await;
    let mut every = tokio::time::interval(RECLAIM_EVERY);
    every.tick().await;
    loop {
        every.tick().await;
        if read(&dir).is_some_and(|held| held.pid == manifest.pid) {
            continue;
        }
        claim(&dir, &manifest, &client, alive).await;
    }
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
        let dir = root.path().join("host/org-1");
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

    #[tokio::test]
    async fn a_live_healthy_holder_keeps_it_and_a_dead_one_loses_it() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let held_at = format!("http://{}", listener.local_addr().unwrap());
        let app =
            axum::Router::new().route("/trpc/health.check", axum::routing::get(|| async { "{}" }));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().to_path_buf();
        let holder = Manifest {
            pid: 4_000_000,
            ..ours(&held_at)
        };
        write(&dir, &holder).unwrap();
        let client = reqwest::Client::new();
        let me = ours("http://127.0.0.1:1");
        assert!(!claim(&dir, &me, &client, |_| true).await);
        assert_eq!(read(&dir), Some(holder.clone()));
        assert!(claim(&dir, &me, &client, |_| false).await);
        assert_eq!(read(&dir), Some(me.clone()));
        // Its own claim again is not a holder to yield to.
        assert!(claim(&dir, &me, &client, |_| true).await);
    }
}
