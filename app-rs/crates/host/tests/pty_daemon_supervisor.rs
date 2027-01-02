//! The supervisor starts the Rust daemon from the host binary, as the terminal layer does.

use std::time::Duration;

use organon_next_host::pty_daemon::manifest::Namespace;
use organon_next_host::pty_daemon::supervisor::{Options, Supervisor};
use organon_next_host::pty_daemon::{expected_version, probe, process_tree};

#[tokio::test]
async fn the_supervisor_starts_the_rust_daemon_and_keeps_it_through_a_refused_update() {
    let home = tempfile::tempdir().unwrap();
    // The daemon's socket path must stay short.
    let tmp = tempfile::Builder::new()
        .prefix("s")
        .tempdir_in("/tmp")
        .unwrap();
    let namespace = || {
        Namespace::new(
            "org-test",
            home.path().to_str(),
            "/nonexistent",
            None,
            tmp.path(),
        )
    };
    let sup = Supervisor::new(Options {
        namespace: namespace(),
        daemon: env!("CARGO_BIN_EXE_organon-next-host").into(),
        auto_update: false,
        kill_stale_for_dev: false,
        host_trustd: Some(false),
    });
    let spawned = sup.ensure().await.unwrap();
    let hello = |socket: std::path::PathBuf| async move {
        probe::hello(
            &socket,
            Duration::from_secs(2),
            &mut probe::Attempt::default(),
        )
        .await
        .unwrap()
    };
    let ack = hello(spawned.socket_path.clone()).await;
    assert_eq!(
        (ack.version.as_str(), ack.pid),
        (expected_version(), Some(spawned.pid))
    );
    assert_eq!(namespace().read().unwrap().pid, i64::from(spawned.pid));

    // The Rust daemon cannot hand off yet: the update is refused and the daemon stays.
    assert!(sup.update().await.is_err());
    assert_eq!(sup.instance().unwrap().pid, spawned.pid);
    assert!(process_tree::is_alive(spawned.pid));
    assert_eq!(
        hello(spawned.socket_path.clone()).await.pid,
        Some(spawned.pid)
    );

    sup.stop().await;
    assert!(!process_tree::is_alive(spawned.pid));
}
