//! The host alone stops when it cannot migrate its own database (phase 13 R3), with the exit code
//! the desktop shows as a migration error.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn a_failed_migration_stops_the_host_alone() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let migrations = dir.path().join("drizzle");
    std::fs::create_dir_all(migrations.join("meta"))?;
    std::fs::write(migrations.join("0000_bad.sql"), "CREATE TABLE;")?;
    std::fs::write(
        migrations.join("meta/_journal.json"),
        r#"{"version":"7","dialect":"sqlite","entries":[{"idx":0,"version":"6","when":1000,"tag":"0000_bad","breakpoints":true}]}"#,
    )?;
    let mut host = Command::new(env!("CARGO_BIN_EXE_organon-next-host"))
        .arg("serve")
        .env_clear()
        .env("HOME", dir.path())
        .env("HOST_DB_PATH", dir.path().join("host.db"))
        .env("HOST_MIGRATIONS_FOLDER", &migrations)
        .env("HOST_SERVICE_SECRET", "secret")
        .env("ORGANON_NEXT_HOST_PORT", "0")
        .env("ORGANON_NEXT_HOST_ONLY", "1")
        .env("ORGANON_NEXT_SELF_START", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(status) = host.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            host.kill()?;
            anyhow::bail!("the host kept running after its migration failed");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut host.stderr.take().unwrap(), &mut stderr)?;
    assert_eq!(status.code(), Some(78), "{stderr}");
    assert!(
        stderr.contains("host database migration failed"),
        "{stderr}"
    );
    Ok(())
}
