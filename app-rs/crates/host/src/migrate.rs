//! Runs the host database's migrations as host-service's `createDb` does (db/db.ts and
//! shared/sqlite-migrations/runMigrations.ts): drizzle's migration folder, the set of recorded
//! `created_at` values rather than a watermark, foreign keys off while migrating, and no new
//! foreign key violation allowed. Both hosts run this at start until host-service retires
//! (phase 13); the write lock is taken before the applied set is read, so they never apply the
//! same migration twice.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

/// How many copies of the database `backups` keeps.
const BACKUPS_KEPT: usize = 3;

/// The database refused a migration: a statement failed or it added a foreign key violation.
/// Starting again changes nothing, unlike a busy database, a full disk or a failed backup.
#[derive(Debug)]
pub struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the database refused a migration")
    }
}

/// Whether `error` is the database refusing a migration (`Refused`).
pub fn refused(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Refused>().is_some()
}

/// A failed migration statement, marked `Refused` unless SQLite failed for a passing reason.
fn statement_error(error: rusqlite::Error) -> anyhow::Error {
    use rusqlite::ErrorCode::{
        CannotOpen, DatabaseBusy, DatabaseLocked, DiskFull, OutOfMemory, SystemIoFailure,
    };
    let passing = matches!(
        error.sqlite_error_code(),
        Some(DatabaseBusy | DatabaseLocked | DiskFull | SystemIoFailure | OutOfMemory | CannotOpen)
    );
    let error = anyhow::Error::from(error);
    if passing {
        error
    } else {
        error.context(Refused)
    }
}

struct Migration {
    when: i64,
    hash: String,
    statements: Vec<String>,
}

/// `readMigrationFiles` (drizzle-orm/migrator.js): journal order, the file split at
/// `--> statement-breakpoint`, and the sha256 of the whole file.
fn read_migrations(folder: &Path) -> Result<Vec<Migration>> {
    let journal: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.join("meta/_journal.json")).context("no meta/_journal.json")?,
    )?;
    let entries = journal["entries"]
        .as_array()
        .context("the journal has no entries")?;
    entries
        .iter()
        .map(|entry| {
            let tag = entry["tag"].as_str().context("an entry has no tag")?;
            let when = entry["when"].as_i64().context("an entry has no when")?;
            let text = String::from_utf8_lossy(
                &std::fs::read(folder.join(format!("{tag}.sql")))
                    .with_context(|| format!("no {tag}.sql"))?,
            )
            .into_owned();
            let hash = Sha256::digest(text.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let statements = text
                .split("--> statement-breakpoint")
                .map(str::to_owned)
                .collect();
            Ok(Migration {
                when,
                hash,
                statements,
            })
        })
        .collect()
}

fn applied(conn: &Connection) -> Result<HashSet<i64>> {
    let mut statement =
        conn.prepare("SELECT CAST(created_at AS INTEGER) FROM \"__drizzle_migrations\"")?;
    let rows = statement.query_map([], |r| r.get::<_, Option<i64>>(0))?;
    Ok(rows.filter_map(|r| r.ok().flatten()).collect())
}

/// `foreign_key_check` counts per child table, parent table and constraint.
fn violations(conn: &Connection) -> Result<BTreeMap<String, usize>> {
    let mut statement = conn.prepare("PRAGMA foreign_key_check")?;
    let rows = statement.query_map([], |r| {
        Ok(format!(
            "{}→{}#{}",
            r.get::<_, String>(0)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?
        ))
    })?;
    let mut counts = BTreeMap::new();
    for key in rows {
        *counts.entry(key?).or_insert(0) += 1;
    }
    Ok(counts)
}

/// Creates `path` empty with mode 0600 when it is missing, so SQLite (which gives a database it
/// creates 0644, and its `-wal` and `-shm` the database's mode) never makes it readable by others.
/// An existing file is left as it is.
pub(crate) fn create_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        other => other.map(drop),
    }
}

/// Drops the group and other bits of `path` when it is a regular file: only the mode changes,
/// never the owner or the content. A missing file or a symlink is left alone.
pub(crate) fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mode = meta.permissions().mode();
    if !meta.file_type().is_file() || mode & 0o077 == 0 {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & !0o077))
}

/// `db_path` and its `-wal` and `-shm` made 0600 (32-1): files from older builds are 0644. A
/// failure is logged and the start goes on: the host must not stop over a file's mode.
fn make_database_private(db_path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = db_path.as_os_str().to_owned();
        name.push(suffix);
        if let Err(error) = make_private(Path::new(&name)) {
            eprintln!(
                "[front-door] could not make {} private: {error}",
                Path::new(&name).display()
            );
        }
    }
}

/// A copy of the database in `dir` before migrating, keeping the newest few.
fn back_up(conn: &Connection, dir: &Path, now_ms: i64) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join(format!("host-{now_ms}.db"));
    // Written under another name first: a copy cut short (disk full, the process stopped) is
    // never taken for the newest backup.
    let partial = dir.join(format!("host-{now_ms}.db.partial"));
    let _ = std::fs::remove_file(&partial);
    // `VACUUM INTO` accepts an empty file, and keeps its mode.
    let copied = create_private(&partial)
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()])
                .map_err(anyhow::Error::from)
        })
        .and_then(|_| std::fs::rename(&partial, &target).map_err(anyhow::Error::from));
    if let Err(error) = copied {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    let mut copies: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("host-") && n.ends_with(".db"))
        })
        .collect();
    copies.sort();
    for old in copies.iter().rev().skip(BACKUPS_KEPT) {
        let _ = std::fs::remove_file(old);
    }
    Ok(target)
}

/// Applies every migration in `folder` that `db_path` has not recorded, and answers how many.
/// A copy goes to `backups` first when there is something to apply.
pub fn migrate(
    db_path: &Path,
    folder: &Path,
    backups: Option<&Path>,
    now_ms: i64,
) -> Result<usize> {
    let migrations = read_migrations(folder)?;
    if let Some(dir) = db_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    create_private(db_path).with_context(|| format!("could not create {}", db_path.display()))?;
    make_database_private(db_path);
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {}", db_path.display()))?;
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
    ensure!(mode.eq_ignore_ascii_case("wal"), "journal_mode is {mode}");
    // Generated table rebuilds turn foreign keys off themselves, which is a no-op inside the
    // transaction below; off on the connection, they run as written.
    conn.pragma_update(None, "foreign_keys", false)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS \"__drizzle_migrations\" (
            id SERIAL PRIMARY KEY, hash text NOT NULL, created_at numeric)",
    )?;
    let done = applied(&conn)?;
    if migrations.iter().all(|m| done.contains(&m.when)) {
        return Ok(0);
    }
    if let Some(dir) = backups {
        back_up(&conn, dir, now_ms).context("could not back up the database")?;
    }
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let applied_now = (|| -> Result<usize> {
        // Under the lock, so a write committed meanwhile is not counted as a new violation.
        let before = violations(&conn)?;
        let done = applied(&conn)?;
        let mut count = 0;
        for migration in migrations.iter().filter(|m| !done.contains(&m.when)) {
            for statement in &migration.statements {
                conn.execute_batch(statement).map_err(statement_error)?;
            }
            conn.execute(
                "INSERT INTO \"__drizzle_migrations\" (\"hash\", \"created_at\") VALUES (?1, ?2)",
                rusqlite::params![migration.hash, migration.when],
            )?;
            count += 1;
        }
        let after = violations(&conn)?;
        let introduced: Vec<_> = after
            .iter()
            .filter(|(key, count)| **count > before.get(*key).copied().unwrap_or(0))
            .collect();
        if !introduced.is_empty() {
            return Err(anyhow::anyhow!(
                "a migration introduced foreign key violations: {introduced:?}"
            )
            .context(Refused));
        }
        Ok(count)
    })();
    match applied_now {
        Ok(count) => {
            conn.execute_batch("COMMIT")?;
            Ok(count)
        }
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

/// `createChatDb` at start (7-8c-4, 7-8c-5): `chat.db` beside the host database, created and
/// migrated here. host-service does so only on its first chat, and with no host-service nothing
/// else would. Not backed up, as host-service does not back it up either.
pub fn migrate_chat_db(host_db: &Path, folder: &Path) -> Result<usize> {
    let path = crate::chat_db::chat_db_path(host_db).context("the host database has no folder")?;
    migrate(&path, folder, None, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(entries: &[(&str, i64, &str)]) -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir(dir.path().join("meta"))?;
        let mut journal = Vec::new();
        for (idx, (tag, when, sql)) in entries.iter().enumerate() {
            std::fs::write(dir.path().join(format!("{tag}.sql")), sql)?;
            journal.push(serde_json::json!({ "idx": idx, "version": "6", "when": when, "tag": tag, "breakpoints": true }));
        }
        std::fs::write(
            dir.path().join("meta/_journal.json"),
            serde_json::json!({ "version": "7", "dialect": "sqlite", "entries": journal })
                .to_string(),
        )?;
        Ok(dir)
    }

    const TABLE: (&str, i64, &str) = ("0000_t", 1_000, "CREATE TABLE `t` (`id` text PRIMARY KEY);");
    const COLUMN: (&str, i64, &str) = ("0001_c", 3_000, "ALTER TABLE `t` ADD `c` text;");
    const LOW: (&str, i64, &str) = ("0002_low", 2_000, "ALTER TABLE `t` ADD `low` text;");

    fn columns(path: &Path) -> Result<Vec<String>> {
        let conn = Connection::open(path)?;
        let mut s = conn.prepare("PRAGMA table_info(t)")?;
        let names = s.query_map([], |r| r.get::<_, String>(1))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    #[test]
    fn applies_by_set_with_drizzles_hash_and_backs_up_first() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let backups = db.path().join("backups");
        let first = folder(&[TABLE, COLUMN])?;
        assert_eq!(migrate(&path, first.path(), Some(&backups), 1)?, 2);
        // A migration below the highest recorded `when` still runs (set, not watermark).
        let later = folder(&[TABLE, COLUMN, LOW])?;
        assert_eq!(migrate(&path, later.path(), Some(&backups), 2)?, 1);
        assert_eq!(migrate(&path, later.path(), Some(&backups), 3)?, 0);
        assert_eq!(columns(&path)?, ["id", "c", "low"]);
        let hash: String = Connection::open(&path)?.query_row(
            "SELECT hash FROM __drizzle_migrations WHERE created_at = 1000",
            [],
            |r| r.get(0),
        )?;
        let expected: String = Sha256::digest(TABLE.2.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hash, expected);
        // Backups only when something was applied: the first run's copy and the second's.
        assert_eq!(std::fs::read_dir(&backups)?.count(), 2);
        Ok(())
    }

    #[test]
    fn a_failing_migration_rolls_back_the_batch() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let broken = folder(&[
            TABLE,
            ("0001_bad", 3_000, "ALTER TABLE `missing` ADD `x` text;"),
        ])?;
        assert!(refused(
            &migrate(&path, broken.path(), None, 1).unwrap_err()
        ));
        let conn = Connection::open(&path)?;
        let tables: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 't'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(tables, 0);
        Ok(())
    }

    #[test]
    fn a_new_foreign_key_violation_rolls_back() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let parent = (
            "0000_p",
            1_000,
            "CREATE TABLE p (id text PRIMARY KEY);--> statement-breakpoint\nCREATE TABLE ch (id text PRIMARY KEY, p text REFERENCES p(id));",
        );
        let orphan = ("0001_o", 2_000, "INSERT INTO ch VALUES ('a', 'nope');");
        assert!(refused(
            &migrate(&path, folder(&[parent, orphan])?.path(), None, 1).unwrap_err()
        ));
        assert_eq!(migrate(&path, folder(&[parent])?.path(), None, 2)?, 1);
        Ok(())
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_new_database_and_its_backups_are_private() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let backups = db.path().join("backups");
        migrate(&path, folder(&[TABLE])?.path(), Some(&backups), 1)?;
        assert_eq!(mode(&path), 0o600);
        migrate(&path, folder(&[TABLE, COLUMN])?.path(), Some(&backups), 2)?;
        let copies: Vec<_> = std::fs::read_dir(&backups)?.flatten().collect();
        assert_eq!(copies.len(), 2);
        for copy in copies {
            assert_eq!(mode(&copy.path()), 0o600);
        }
        Ok(())
    }

    #[test]
    fn an_existing_open_database_is_made_private_without_other_changes() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let db = tempfile::tempdir()?;
        let path = db.path().join("chat.db");
        migrate(&path, folder(&[TABLE])?.path(), None, 1)?;
        // Another connection keeps `-wal` and `-shm` there, as a running desktop does.
        let other = Connection::open(&path)?;
        other.pragma_update(None, "journal_mode", "WAL")?;
        other.execute("INSERT INTO t (id) VALUES ('kept')", [])?;
        let wal = db.path().join("chat.db-wal");
        let shm = db.path().join("chat.db-shm");
        for file in [&path, &wal, &shm] {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644))?;
        }
        let bystander = db.path().join("other.db");
        std::fs::write(&bystander, "x")?;
        std::fs::set_permissions(&bystander, std::fs::Permissions::from_mode(0o644))?;
        assert_eq!(migrate(&path, folder(&[TABLE])?.path(), None, 2)?, 0);
        for file in [&path, &wal, &shm] {
            assert_eq!(mode(file), 0o600, "{}", file.display());
        }
        assert_eq!(mode(&bystander), 0o644);
        let kept: String = other.query_row("SELECT id FROM t", [], |r| r.get(0))?;
        assert_eq!(kept, "kept");
        Ok(())
    }

    #[test]
    fn make_private_only_drops_bits_and_skips_symlinks() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let owner_only = dir.path().join("a");
        std::fs::write(&owner_only, "")?;
        std::fs::set_permissions(&owner_only, std::fs::Permissions::from_mode(0o400))?;
        make_private(&owner_only)?;
        assert_eq!(mode(&owner_only), 0o400);
        let target = dir.path().join("target");
        std::fs::write(&target, "")?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644))?;
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link)?;
        make_private(&link)?;
        assert_eq!(mode(&target), 0o644);
        make_private(&dir.path().join("missing"))?;
        Ok(())
    }

    /// A backup that cannot be written is not the database refusing the migration (R3).
    #[test]
    fn a_failed_backup_is_not_refused() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let not_a_folder = db.path().join("backups");
        std::fs::write(&not_a_folder, "")?;
        let error = migrate(&path, folder(&[TABLE])?.path(), Some(&not_a_folder), 1).unwrap_err();
        assert!(!refused(&error), "{error:#}");
        Ok(())
    }

    #[test]
    fn backups_keep_the_newest_three() -> Result<()> {
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let backups = db.path().join("backups");
        let mut entries = vec![TABLE];
        let extra: Vec<(String, i64, String)> = (0..4)
            .map(|i| {
                (
                    format!("000{}_x{i}", i + 1),
                    10 + i,
                    format!("ALTER TABLE `t` ADD `x{i}` text;"),
                )
            })
            .collect();
        migrate(&path, folder(&entries)?.path(), Some(&backups), 1)?;
        for (i, (tag, when, sql)) in extra.iter().enumerate() {
            entries.push((tag.as_str(), *when, sql.as_str()));
            migrate(
                &path,
                folder(&entries)?.path(),
                Some(&backups),
                2 + i as i64,
            )?;
        }
        let mut names: Vec<String> = std::fs::read_dir(&backups)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["host-3.db", "host-4.db", "host-5.db"]);
        Ok(())
    }

    #[test]
    fn host_services_own_migrations_apply_to_an_empty_database() -> Result<()> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host-migrations");
        let db = tempfile::tempdir()?;
        let path = db.path().join("host.db");
        let count = migrate(&path, &folder, None, 1)?;
        assert!(count > 40, "applied {count}");
        assert_eq!(migrate(&path, &folder, None, 2)?, 0);
        Ok(())
    }
}
