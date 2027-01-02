//! `organon-next-host prune-resume-copies`: a one-time cleanup of the journal copies resumes left
//! before a resume moved the journal. Each resume copied the whole journal into the new chat and
//! closed the old one, which kept its copy until retention. This empties the journal of a closed
//! chat only when another chat on the same agent session already holds every row of it, exactly.
//! The closed chat's row stays, as a resume now leaves it: the old ID still leads to the chat that
//! went on. Runs only against a `chat.db` no host has open (the installer, with the app quit).

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub db: PathBuf,
    pub dry_run: bool,
    /// Writes the shrunk database here (it must not exist), for the caller to swap in.
    pub vacuum_into: Option<PathBuf>,
    /// Shrinks the database in place: needs about its size free again on its volume.
    pub vacuum: bool,
}

pub fn parse_args(args: &[String]) -> Result<Options> {
    let mut options = Options::default();
    for arg in args {
        match arg.split_once('=') {
            Some(("--db", path)) if !path.is_empty() => options.db = PathBuf::from(path),
            Some(("--vacuum-into", path)) if !path.is_empty() => {
                options.vacuum_into = Some(PathBuf::from(path));
            }
            None if arg == "--dry-run" => options.dry_run = true,
            None if arg == "--vacuum" => options.vacuum = true,
            _ => bail!("unknown argument {arg:?}"),
        }
    }
    ensure!(!options.db.as_os_str().is_empty(), "--db=PATH is required");
    ensure!(
        !(options.vacuum && options.vacuum_into.is_some()),
        "--vacuum and --vacuum-into cannot go together"
    );
    Ok(options)
}

/// Refuses a database that a host may have open: one whose write-ahead log still holds pages,
/// or one another connection holds. The exclusive lock is then kept until the run ends.
fn open_alone(db: &Path) -> Result<Connection> {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    if let Ok(meta) = std::fs::metadata(&wal) {
        ensure!(
            meta.len() == 0,
            "{} is not empty: quit the app first",
            wal.display()
        );
    }
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("could not open {}", db.display()))?;
    conn.busy_timeout(Duration::ZERO)?;
    conn.pragma_update(None, "locking_mode", "exclusive")?;
    conn.execute_batch("begin exclusive; commit;")
        .context("chat.db is in use: quit the app first")?;
    Ok(conn)
}

/// A closed chat with a journal and an agent session, oldest first, so the newest copy stays.
struct Candidate {
    id: String,
    updated_at: i64,
    scope: String,
    harness: String,
    native_id: String,
    profile: Option<String>,
}

fn candidates(conn: &Connection, profile: &str) -> Result<Vec<Candidate>> {
    Ok(conn
        .prepare(&format!(
            "select s.session_id, s.scope_id, s.harness, s.harness_session_id, {profile},
                    s.updated_at
               from chat_sessions_local s
              where coalesce(s.closed_at, 0) != 0 and s.harness_session_id is not null
                and exists (select 1 from chat_journal j where j.session_id = s.session_id)
              order by s.updated_at, s.rowid"
        ))?
        .query_map([], |row| {
            Ok(Candidate {
                id: row.get(0)?,
                scope: row.get(1)?,
                harness: row.get(2)?,
                native_id: row.get(3)?,
                profile: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Another chat on the same agent session, for the same agent profile, whose current journal has
/// every row of `chat` with the same seq, time and event. Those `emptied` do not count, nor a
/// closed one older than `chat`, which retention could delete first.
fn held_elsewhere(
    conn: &Connection,
    chat: &Candidate,
    emptied: &HashSet<String>,
    profile: &str,
) -> Result<bool> {
    let others: Vec<(String, String)> = conn
        .prepare(&format!(
            "select session_id, epoch from chat_sessions_local
              where scope_id = ?1 and harness = ?2 and harness_session_id = ?3
                and {profile} is ?4 and session_id != ?5
                and (coalesce(closed_at, 0) = 0 or updated_at >= ?6)
              order by updated_at desc, rowid desc"
        ))?
        .query_map(
            params![
                chat.scope,
                chat.harness,
                chat.native_id,
                chat.profile,
                chat.id,
                chat.updated_at
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    for (other, epoch) in others.into_iter().filter(|(id, _)| !emptied.contains(id)) {
        let missing: bool = conn.query_row(
            "select exists(select 1 from chat_journal j where j.session_id = ?1
                and not exists (select 1 from chat_journal k
                                 where k.session_id = ?2 and k.epoch = ?3 and k.seq = j.seq
                                   and k.ts = j.ts and k.event_json = j.event_json))",
            params![chat.id, other, epoch],
            |row| row.get(0),
        )?;
        if !missing {
            return Ok(true);
        }
    }
    Ok(false)
}

fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

pub fn run(options: &Options) -> Result<Value> {
    let mut conn = open_alone(&options.db)?;
    // A database from before agent profiles has none to match.
    let profile = if conn
        .prepare("select agent_profile_id from chat_sessions_local limit 0")
        .is_ok()
    {
        "agent_profile_id"
    } else {
        "null"
    };
    let before = file_bytes(&options.db);
    let mut emptied = HashSet::new();
    let (mut rows, mut bytes) = (0_i64, 0_i64);
    for chat in candidates(&conn, profile)? {
        let tx = conn.transaction()?;
        if !held_elsewhere(&tx, &chat, &emptied, profile)? {
            continue;
        }
        let (count, size): (i64, i64) = tx.query_row(
            "select count(*), coalesce(sum(length(cast(event_json as blob))), 0)
               from chat_journal where session_id = ?1",
            [&chat.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !options.dry_run {
            tx.execute("delete from chat_journal where session_id = ?1", [&chat.id])?;
            tx.execute(
                "delete from chat_sync_state where session_id = ?1",
                [&chat.id],
            )?;
            tx.commit()?;
        }
        emptied.insert(chat.id);
        rows += count;
        bytes += size;
    }
    let mut summary = json!({
        "dryRun": options.dry_run,
        "sessions": emptied.len(),
        "rows": rows,
        "eventBytes": bytes,
        "fileBytesBefore": before,
    });
    if options.dry_run {
        return Ok(summary);
    }
    if let Some(into) = &options.vacuum_into {
        ensure!(file_bytes(into) == 0, "{} is not empty", into.display());
        // Made private before SQLite writes to it, which takes an empty file as its own.
        crate::migrate::create_private(into)?;
        crate::migrate::make_private(into)?;
        conn.execute("vacuum into ?1", [into.display().to_string()])?;
        // On macOS `sync_all` is F_FULLFSYNC, so the copy is on the disk before it is reported.
        std::fs::File::open(into)?.sync_all()?;
        summary["vacuumedInto"] = json!(into);
        summary["fileBytesAfter"] = json!(file_bytes(into));
    } else if options.vacuum {
        conn.execute_batch("vacuum")?;
        summary["fileBytesAfter"] = json!(file_bytes(&options.db));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "
        create table chat_journal (session_id text not null, epoch text not null,
            seq integer not null, ts integer not null, event_json text not null,
            primary key (session_id, epoch, seq));
        create table chat_sessions_local (session_id text primary key not null,
            scope_id text not null, harness text not null, harness_session_id text,
            epoch text not null, status text not null, title text,
            queued_count integer default 0 not null, updated_at integer not null,
            closed_at integer, closed_by_user integer default false not null,
            agent_config_id text, agent_profile_id text);
        create table chat_sync_state (session_id text primary key not null, epoch text not null,
            pushed_seq integer default 0 not null, updated_at integer not null);";

    struct Fixture {
        _dir: tempfile::TempDir,
        db: PathBuf,
    }

    /// `(id, native, updated, closed, closed_by_user, events)`.
    type Chat<'a> = (&'a str, &'a str, i64, bool, bool, &'a [&'a str]);

    fn fixture(chats: &[Chat]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("chat.db");
        let conn = Connection::open(&db).unwrap();
        conn.pragma_update(None, "journal_mode", "wal").unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        for (id, native, updated, closed, by_user, events) in chats {
            conn.execute(
                "insert into chat_sessions_local (session_id, scope_id, harness, harness_session_id,
                    epoch, status, updated_at, closed_at, closed_by_user)
                 values (?1, 'w', 'claude-acp', ?2, ?1 || '-e', 'idle', ?3, ?4, ?5)",
                params![id, native, updated, closed.then_some(*updated), by_user],
            )
            .unwrap();
            conn.execute(
                "insert into chat_sync_state values (?1, ?1 || '-e', 0, 1)",
                [id],
            )
            .unwrap();
            for (seq, event) in events.iter().enumerate() {
                conn.execute(
                    "insert into chat_journal values (?1, ?1 || '-e', ?2, ?2 * 10, ?3)",
                    params![id, seq as i64 + 1, event],
                )
                .unwrap();
            }
        }
        drop(conn);
        Fixture { _dir: dir, db }
    }

    fn journal(db: &Path, id: &str) -> i64 {
        let conn = Connection::open(db).unwrap();
        conn.query_row(
            "select count(*) from chat_journal where session_id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn rows(db: &Path, table: &str, id: &str) -> i64 {
        let conn = Connection::open(db).unwrap();
        conn.query_row(
            &format!("select count(*) from {table} where session_id = ?1"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn options(db: &Path) -> Options {
        Options {
            db: db.to_owned(),
            ..Options::default()
        }
    }

    #[test]
    fn prune_resume_copies_empties_only_full_copies() {
        let f = fixture(&[
            // A resume chain: a -> b -> c, each a full copy of the one before.
            ("a", "n1", 1, true, false, &["e1", "e2"]),
            ("b", "n1", 2, true, false, &["e1", "e2", "e3"]),
            ("c", "n1", 3, false, false, &["e1", "e2", "e3", "e4"]),
            // Closed by its owner with history found nowhere else.
            ("mine", "n2", 4, true, true, &["x1", "x2"]),
            // Open, though another chat holds all of it.
            ("open", "n3", 5, false, false, &["o1"]),
            ("open-copy", "n3", 6, false, false, &["o1", "o2"]),
            // Closed, but its last row differs from the chat that went on.
            ("partial", "n4", 7, true, false, &["p1", "p2"]),
            ("partial-next", "n4", 8, false, false, &["p1", "changed"]),
            // Two closed chats with the same journal: one must keep it.
            ("twin-1", "n5", 9, true, false, &["t1"]),
            ("twin-2", "n5", 10, true, false, &["t1"]),
            // The same rows on another agent session do not count.
            ("other-agent", "n6", 11, true, false, &["e1", "e2"]),
            // Held only by a closed chat older than itself, which retention would delete first.
            ("older-holder", "n7", 12, true, false, &["h1", "h2"]),
            ("newer-copy", "n7", 13, true, false, &["h1"]),
        ]);
        let dry = run(&Options {
            dry_run: true,
            ..options(&f.db)
        })
        .unwrap();
        assert_eq!(dry["sessions"], 3, "{dry}");
        assert_eq!(journal(&f.db, "a"), 2, "a dry run changes nothing");

        let done = run(&options(&f.db)).unwrap();
        assert_eq!(done["sessions"], 3, "{done}");
        assert_eq!(done["rows"], 2 + 3 + 1);
        assert_eq!(done["eventBytes"], 2 * (2 + 3 + 1));
        for (id, left) in [
            ("a", 0),
            ("b", 0),
            ("c", 4),
            ("mine", 2),
            ("open", 1),
            ("open-copy", 2),
            ("partial", 2),
            ("partial-next", 2),
            ("twin-1", 0),
            ("twin-2", 1),
            ("other-agent", 2),
            ("older-holder", 2),
            ("newer-copy", 1),
        ] {
            assert_eq!(journal(&f.db, id), left, "{id}");
            // The row stays as the pointer to the chat that went on.
            assert_eq!(rows(&f.db, "chat_sessions_local", id), 1, "{id}");
        }
        assert_eq!(rows(&f.db, "chat_sync_state", "a"), 0);
        assert_eq!(rows(&f.db, "chat_sync_state", "mine"), 1);
        // A second run finds nothing more.
        assert_eq!(run(&options(&f.db)).unwrap()["sessions"], 0);
    }

    #[test]
    fn prune_resume_copies_vacuums_into_another_file() {
        let f = fixture(&[
            ("a", "n1", 1, true, false, &["e1"]),
            ("b", "n1", 2, false, false, &["e1", "e2"]),
        ]);
        // A copy of chat.db comes without its -wal and -shm, as the fixture's closed database.
        for side in ["chat.db-wal", "chat.db-shm"] {
            assert!(!f.db.with_file_name(side).exists(), "{side}");
        }
        // An empty file made ahead, readable by others, is taken and made private.
        let into = f.db.with_file_name("shrunk.db");
        std::fs::write(&into, "").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&into, std::fs::Permissions::from_mode(0o644)).unwrap();
        let done = run(&Options {
            vacuum_into: Some(into.clone()),
            ..options(&f.db)
        })
        .unwrap();
        assert_eq!(done["sessions"], 1, "{done}");
        let mode = std::fs::metadata(&into).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(journal(&into, "b"), 2);
        assert_eq!(journal(&into, "a"), 0);
        // A file with content is not overwritten.
        assert!(
            run(&Options {
                vacuum_into: Some(into),
                ..options(&f.db)
            })
            .is_err()
        );
        assert!(
            run(&Options {
                vacuum: true,
                ..options(&f.db)
            })
            .is_ok()
        );
    }

    #[test]
    fn prune_resume_copies_refuses_a_database_in_use() {
        let f = fixture(&[
            ("a", "n1", 1, true, false, &["e1"]),
            ("b", "n1", 2, false, false, &["e1", "e2"]),
        ]);
        // A host holds it open, as the app does while it runs.
        let live = Connection::open(&f.db).unwrap();
        live.query_row("select count(*) from chat_journal", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
        let error = run(&options(&f.db)).unwrap_err();
        assert!(format!("{error:#}").contains("quit the app"), "{error:#}");
        drop(live);
        assert_eq!(journal(&f.db, "a"), 1);
        assert_eq!(run(&options(&f.db)).unwrap()["sessions"], 1);
    }

    #[test]
    fn prune_resume_copies_parses_its_arguments() {
        let args =
            |list: &[&str]| parse_args(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let parsed = args(&["--db=/x/chat.db", "--vacuum-into=/y/out.db", "--dry-run"]).unwrap();
        assert_eq!(parsed.db, PathBuf::from("/x/chat.db"));
        assert_eq!(parsed.vacuum_into, Some(PathBuf::from("/y/out.db")));
        assert!(parsed.dry_run);
        assert!(args(&[]).is_err());
        assert!(args(&["--db=/x", "--vacuum", "--vacuum-into=/y"]).is_err());
        assert!(args(&["--db=/x", "--nope"]).is_err());
    }
}
