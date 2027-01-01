//! The one-time move of the desktop's automations from `local.db` into `host.db` (phase 29,
//! D-134). A copy of `local.db` is made first; the rows are copied in one transaction, checked,
//! and only then deleted from `local.db`. The tables stay there, empty, so an older build still
//! opens it. A marker row in `host_imports` makes later starts do nothing.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};

/// Set to `1` to run the import at host start. Off until the host serves `automation.*`
/// (step 29-4): until then the desktop still writes automations to `local.db`.
pub const SWITCH: &str = "ORGANON_NEXT_AUTOMATIONS_IMPORT";

/// The copy of `local.db` made before the import, beside it.
pub const BACKUP_NAME: &str = "local.db.pre-29.bak";

const MARKER: &str = "automations";

/// Parent first: `host.db` enforces foreign keys, `local.db` does not.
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

/// Moves the automations in `local_db` into `host_db`, a migrated host database. Answers the
/// rows copied per table, or `None` when there was nothing to do: the marker is there, or there
/// is no `local.db`. On an error `local.db` keeps its rows and no marker is written, so the
/// next start tries again; rows already copied are not copied twice.
pub fn import(host_db: &Path, local_db: &Path, now_ms: i64) -> Result<Option<[usize; 4]>> {
    let mut host = crate::db::open_read_write(host_db)?;
    if marked(&host)? || !local_db.exists() {
        return Ok(None);
    }
    back_up(local_db).context("could not back up local.db")?;
    let ids = copy(&mut host, local_db)?;
    verify(&host, &ids)?;
    delete_imported(local_db, &ids).context("could not delete the imported rows from local.db")?;
    let counts = ids.each_ref().map(Vec::len);
    let counts_json = serde_json::json!({
        "automations": counts[0],
        "automation_triggers": counts[1],
        "automation_runs": counts[2],
        "automation_prompt_versions": counts[3],
    });
    host.execute(
        "INSERT INTO host_imports (name, imported_at, counts_json) VALUES (?1, ?2, ?3)",
        rusqlite::params![MARKER, now_ms, counts_json.to_string()],
    )?;
    Ok(Some(counts))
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

/// `local.db.pre-29.bak`, once: an online copy (`VACUUM INTO`), since the desktop may have the
/// database open in WAL mode.
fn back_up(local_db: &Path) -> Result<()> {
    let target = local_db.with_file_name(BACKUP_NAME);
    if target.exists() {
        return Ok(());
    }
    // Written under another name first: a copy cut short is never taken for the backup.
    let partial = local_db.with_file_name(format!("{BACKUP_NAME}.partial"));
    let _ = std::fs::remove_file(&partial);
    let copied = crate::db::open_read_only(local_db)
        .and_then(|conn| {
            conn.busy_timeout(Duration::from_secs(5))?;
            conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
            Ok(())
        })
        .and_then(|()| std::fs::rename(&partial, &target).map_err(anyhow::Error::from));
    if copied.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    copied
}

/// `local.db` as a read-only URI for `ATTACH`, so the copy never takes its write lock.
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

/// Copies every row whose parent automation exists, by id, in one transaction. A row whose id
/// is already in `host.db` is kept as it is there.
fn copy(host: &mut Connection, local_db: &Path) -> Result<Imported> {
    host.execute("ATTACH DATABASE ?1 AS src", [read_only_uri(local_db)?])?;
    let copied = (|| {
        let tx = host.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut ids = Imported::default();
        for (i, (table, columns)) in TABLES.iter().enumerate() {
            let present: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM src.sqlite_master WHERE type = 'table' AND name = ?1)",
                [table],
                |r| r.get(0),
            )?;
            if !present {
                continue;
            }
            let filter = if i == 0 {
                ""
            } else {
                " WHERE automation_id IN (SELECT id FROM main.automations)"
            };
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO main.{table} ({columns}) \
                     SELECT {columns} FROM src.{table}{filter}"
                ),
                [],
            )?;
            let mut select = tx.prepare(&format!("SELECT id FROM src.{table}{filter}"))?;
            ids[i] = select
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        tx.commit()?;
        anyhow::Ok(ids)
    })();
    let detached = host.execute("DETACH DATABASE src", []);
    let ids = copied?;
    detached?;
    Ok(ids)
}

/// Every copied id is in `host.db`. A row left out by a unique index (another id for the same
/// schedule slot) fails this, and `local.db` keeps its rows.
fn verify(host: &Connection, ids: &Imported) -> Result<()> {
    for ((table, _), ids) in TABLES.iter().zip(ids) {
        let mut exists = host.prepare(&format!(
            "SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"
        ))?;
        let mut missing = 0;
        for id in ids {
            if !exists.query_row([id], |r| r.get::<_, bool>(0))? {
                missing += 1;
            }
        }
        ensure!(
            missing == 0,
            "{missing} of {} {table} rows are not in host.db; local.db is left as it is",
            ids.len()
        );
    }
    Ok(())
}

/// Deletes the rows with these ids from `local.db`, in one transaction, and answers how many.
/// The tables stay (D-134).
pub(crate) fn delete_imported(local_db: &Path, ids: &Imported) -> Result<usize> {
    let mut conn = Connection::open_with_flags(
        local_db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {} for writing", local_db.display()))?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut deleted = 0;
    for ((table, _), ids) in TABLES.iter().zip(ids).rev() {
        if ids.is_empty() {
            continue;
        }
        let mut delete = tx.prepare(&format!("DELETE FROM {table} WHERE id = ?1"))?;
        for id in ids {
            deleted += delete.execute([id])?;
        }
    }
    tx.commit()?;
    Ok(deleted)
}

#[cfg(test)]
mod tests;
