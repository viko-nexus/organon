//! The one-time move of the desktop's automations from `local.db` into `host.db` (phase 29,
//! D-134). `local.db`'s write lock is taken first and held to the end, so the desktop cannot
//! change the rows between the copy and the delete. Then a copy of `local.db` is made, this
//! organization's rows are copied and checked in one `host.db` transaction with the marker, and
//! they are deleted from `local.db`. The tables stay there, empty, so an older build still opens
//! it. The marker row in `host_imports` makes later starts do nothing.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};

/// The copy of `local.db` made before the import, beside it.
pub const BACKUP_NAME: &str = "local.db.pre-29.bak";

const MARKER: &str = "automations";
/// Why the last try failed; removed with the marker's write.
const FAILED: &str = "automations.failed";

/// Parent first: `host.db` enforces foreign keys.
const TABLES: [(&str, &str); 4] = [
    (
        "automations",
        "id, organization_id, owner_user_id, name, prompt, agent, target_host_id, v2_project_id, \
         v2_workspace_id, tags, group_name, continue_agent_session, reuse_workspace, enabled, \
         archived_at, created_at, updated_at",
    ),
    (
        "automation_triggers",
        "id, automation_id, kind, config, next_run_at, created_at, updated_at",
    ),
    (
        "automation_runs",
        "id, automation_id, title, trigger_id, scheduled_for, host_id, v2_workspace_id, \
         session_kind, chat_session_id, terminal_session_id, status, error, error_code, \
         dispatched_at, created_at",
    ),
    (
        "automation_prompt_versions",
        "id, automation_id, author_user_id, window_bucket, content, content_hash, source, \
         restored_from_version_id, started_at, updated_at",
    ),
];

/// The ids copied from each table, in `TABLES` order.
pub type Imported = [Vec<String>; 4];

#[derive(Debug, PartialEq, Eq)]
pub struct Moved {
    /// Rows moved per table, in `TABLES` order.
    pub counts: [usize; 4],
    /// Rows whose automation is not in `local.db`: left there, not copied.
    pub orphans: usize,
}

/// Moves `organization`'s automations in `local_db` into `host_db`, a migrated host database.
/// Answers `None` when there was nothing to do: the marker is there, or there is no
/// `local.db`. On an error both databases are left as they were and no marker is written, so
/// the next start tries again.
pub fn import(
    host_db: &Path,
    local_db: &Path,
    organization: &str,
    now_ms: i64,
) -> Result<Option<Moved>> {
    let mut host = crate::db::open_read_write(host_db)?;
    if marked(&host)? || !local_db.exists() {
        return Ok(None);
    }
    let mut local = open_local(local_db)?;
    let local_tx = local
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .context("could not lock local.db")?;
    back_up(local_db).context("could not back up local.db")?;
    host.execute("ATTACH DATABASE ?1 AS src", [read_only_uri(local_db)?])?;
    let moved = (|| {
        let (host_tx, ids, orphans) = copy(&mut host, organization, now_ms)?;
        delete_imported(&local_tx, &ids)?;
        host_tx.commit()?;
        anyhow::Ok(Moved {
            counts: ids.each_ref().map(Vec::len),
            orphans,
        })
    })();
    let _ = host.execute("DETACH DATABASE src", []);
    let moved = moved?;
    // Only fails after a host commit if the disk fails: host.db has the rows, local.db keeps them.
    local_tx
        .commit()
        .context("host.db has the automations, but local.db kept its rows")?;
    if let Err(error) = crate::procedures::automations::store::report_unreadable(&host, now_ms) {
        eprintln!("[automations] could not check the moved schedules: {error:?}");
    }
    Ok(Some(moved))
}

/// Keeps why a try failed, so `automation.list` says so instead of answering no automations.
pub fn record_failure(host_db: &Path, now_ms: i64, error: &str) -> Result<()> {
    let host = crate::db::open_read_write(host_db)?;
    host.execute(
        "INSERT OR REPLACE INTO host_imports (name, imported_at, counts_json) VALUES (?1, ?2, ?3)",
        rusqlite::params![
            FAILED,
            now_ms,
            serde_json::json!({ "error": error }).to_string()
        ],
    )?;
    Ok(())
}

/// Why the move from `local.db` last failed, while no later try has succeeded.
pub fn failure(host: &Connection) -> rusqlite::Result<Option<String>> {
    let json: Option<String> = host
        .query_row(
            "SELECT counts_json FROM host_imports WHERE name = ?1",
            [FAILED],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json.map(|json| {
        serde_json::from_str::<serde_json::Value>(&json)
            .ok()
            .and_then(|v| v.get("error")?.as_str().map(str::to_owned))
            .unwrap_or(json)
    }))
}

fn marked(host: &Connection) -> Result<bool> {
    Ok(host
        .query_row(
            "SELECT 1 FROM host_imports WHERE name = ?1",
            [MARKER],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// `local.db` for writing as the desktop opens it: foreign keys off, since the bundled SQLite
/// turns them on and a cascade would delete rows that were not copied.
fn open_local(local_db: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        local_db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {} for writing", local_db.display()))?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", false)?;
    Ok(conn)
}

/// `local.db.pre-29.bak`, made again on every try until the marker is written: an online copy
/// (`VACUUM INTO`), since the desktop has the database open in WAL mode, synced to disk.
fn back_up(local_db: &Path) -> Result<()> {
    let target = local_db.with_file_name(BACKUP_NAME);
    // Written under another name first: a copy cut short never replaces the backup.
    let partial = local_db.with_file_name(format!("{BACKUP_NAME}.partial"));
    let _ = std::fs::remove_file(&partial);
    let copied = crate::migrate::create_private(&partial)
        .map_err(anyhow::Error::from)
        .and_then(|()| crate::db::open_read_only(local_db))
        .and_then(|conn| {
            conn.busy_timeout(Duration::from_secs(5))?;
            conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
            Ok(())
        })
        .and_then(|()| {
            File::open(&partial)?.sync_all()?;
            std::fs::rename(&partial, &target)?;
            if let Some(dir) = target.parent() {
                File::open(dir)?.sync_all()?;
            }
            Ok(())
        });
    if copied.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    copied
}

/// `local.db` as a read-only URI for `ATTACH`.
fn read_only_uri(path: &Path) -> Result<String> {
    let text = path.to_str().context("local.db's path is not Unicode")?;
    let mut uri = String::from("file:");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/._-~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("?mode=ro");
    Ok(uri)
}

/// Copies `organization`'s automations and their rows from the attached `src` by id, checks
/// every copied id is in `host.db` and writes the marker, in one transaction left for the caller
/// to commit. A row whose id is already in `host.db` is kept as it is there.
fn copy<'a>(
    host: &'a mut Connection,
    organization: &str,
    now_ms: i64,
) -> Result<(Transaction<'a>, Imported, usize)> {
    let tx = host.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut ids = Imported::default();
    let mut orphans = 0;
    let has = |table: &str| -> rusqlite::Result<bool> {
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM src.sqlite_master WHERE type = 'table' AND name = ?1)",
            [table],
            |r| r.get(0),
        )
    };
    if has("automations")? {
        for (i, (table, columns)) in TABLES.iter().enumerate() {
            if !has(table)? {
                continue;
            }
            let filter = if i == 0 {
                "WHERE organization_id = ?1"
            } else {
                let left: i64 = tx.query_row(
                    &format!(
                        "SELECT count(*) FROM src.{table} \
                         WHERE automation_id NOT IN (SELECT id FROM src.automations)"
                    ),
                    [],
                    |r| r.get(0),
                )?;
                orphans += usize::try_from(left)?;
                "WHERE automation_id IN \
                 (SELECT id FROM src.automations WHERE organization_id = ?1)"
            };
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.{table} ({columns}) \
                     SELECT {columns} FROM src.{table} {filter}"
                ),
                [organization],
            )?;
            let mut select = tx.prepare(&format!("SELECT id FROM src.{table} {filter}"))?;
            ids[i] = select
                .query_map([organization], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
    }
    verify(&tx, &ids)?;
    let counts = ids.each_ref().map(Vec::len);
    let counts_json = serde_json::json!({
        "automations": counts[0],
        "automation_triggers": counts[1],
        "automation_runs": counts[2],
        "automation_prompt_versions": counts[3],
        "orphans_left": orphans,
    });
    tx.execute(
        "INSERT INTO host_imports (name, imported_at, counts_json) VALUES (?1, ?2, ?3)",
        rusqlite::params![MARKER, now_ms, counts_json.to_string()],
    )?;
    tx.execute("DELETE FROM host_imports WHERE name = ?1", [FAILED])?;
    Ok((tx, ids, orphans))
}

/// Every copied id is in `host.db`. A row left out by a unique index (another id for the same
/// schedule slot) fails this, and the transaction is dropped.
fn verify(host: &Connection, ids: &Imported) -> Result<()> {
    for ((table, _), ids) in TABLES.iter().zip(ids) {
        let mut exists = host.prepare(&format!(
            "SELECT EXISTS(SELECT 1 FROM main.{table} WHERE id = ?1)"
        ))?;
        let mut missing = 0;
        for id in ids {
            if !exists.query_row([id], |r| r.get::<_, bool>(0))? {
                missing += 1;
            }
        }
        ensure!(
            missing == 0,
            "{missing} of {} {table} rows would not be in host.db; nothing was moved",
            ids.len()
        );
    }
    Ok(())
}

/// Deletes the rows with these ids through `local`, a `local.db` connection with foreign keys
/// off, and answers how many. The tables stay (D-134).
fn delete_imported(local: &Connection, ids: &Imported) -> Result<usize> {
    let mut deleted = 0;
    for ((table, _), ids) in TABLES.iter().zip(ids).rev() {
        if ids.is_empty() {
            continue;
        }
        let mut delete = local.prepare(&format!("DELETE FROM {table} WHERE id = ?1"))?;
        for id in ids {
            deleted += delete.execute([id])?;
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests;
