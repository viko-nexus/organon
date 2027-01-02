use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::*;

const ORG: &str = "org";

struct Dbs {
    _dir: tempfile::TempDir,
    host: PathBuf,
    local: PathBuf,
}

fn manifest(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// A migrated `host.db` and a `local.db` in WAL mode with local-db's own automation tables.
fn dbs() -> Dbs {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join("host.db");
    crate::migrate::migrate(&host, &manifest("host-migrations"), None, 1).unwrap();
    let local = dir.path().join("local.db");
    let sql = std::fs::read_to_string(manifest(
        "../../../app/packages/local-db/drizzle/0062_add_automations.sql",
    ))
    .unwrap()
    .replace("--> statement-breakpoint", "");
    let conn = local_conn(&local);
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch(&sql).unwrap();
    Dbs {
        _dir: dir,
        host,
        local,
    }
}

/// `local.db` as the desktop opens it: foreign keys off.
fn local_conn(path: &Path) -> Connection {
    let conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "foreign_keys", false).unwrap();
    conn
}

fn add_automation(conn: &Connection, id: &str, org: &str, name: &str) {
    conn.execute(
        "INSERT INTO automations (id, organization_id, owner_user_id, name, prompt, agent, tags,
             continue_agent_session, reuse_workspace, enabled, created_at, updated_at)
         VALUES (?1, ?2, 'user', ?3, 'do it', 'claude', '[\"automation\"]', 1, 0, 1, 10, 20)",
        [id, org, name],
    )
    .unwrap();
}

fn add_run(conn: &Connection, id: &str, automation: &str, scheduled_for: Option<i64>) {
    conn.execute(
        "INSERT INTO automation_runs (id, automation_id, title, scheduled_for, status, created_at)
         VALUES (?1, ?2, 'run', ?3, 'dispatched', 30)",
        rusqlite::params![id, automation, scheduled_for],
    )
    .unwrap();
}

/// Two automations with a trigger, two runs and a prompt version, plus a run with no parent.
fn seed(local: &Path) {
    let conn = local_conn(local);
    add_automation(&conn, "a1", ORG, "first");
    add_automation(&conn, "a2", ORG, "second");
    conn.execute(
        "INSERT INTO automation_triggers (id, automation_id, kind, config, next_run_at,
             created_at, updated_at)
         VALUES ('t1', 'a1', 'schedule', '{\"rrule\":\"FREQ=DAILY\"}', 99, 10, 20)",
        [],
    )
    .unwrap();
    add_run(&conn, "r1", "a1", Some(1000));
    add_run(&conn, "r2", "a2", None);
    add_run(&conn, "orphan", "gone", Some(1000));
    conn.execute(
        "INSERT INTO automation_prompt_versions (id, automation_id, author_user_id, window_bucket,
             content, content_hash, source, started_at, updated_at)
         VALUES ('p1', 'a1', 'user', 5, 'do it', 'h', 'human', 10, 20)",
        [],
    )
    .unwrap();
}

fn count(db: &Path, table: &str) -> i64 {
    Connection::open(db)
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn ids(db: &Path, table: &str) -> Vec<String> {
    Connection::open(db)
        .unwrap()
        .prepare(&format!("SELECT id FROM {table} ORDER BY id"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn marker(host: &Path) -> Option<String> {
    Connection::open(host)
        .unwrap()
        .query_row(
            "SELECT counts_json FROM host_imports WHERE name = 'automations'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
}

fn moved(counts: [usize; 4], orphans: usize) -> Option<Moved> {
    Some(Moved { counts, orphans })
}

#[test]
fn imports_into_an_empty_host_db_and_empties_local_db() {
    let dbs = dbs();
    seed(&dbs.local);
    // The desktop keeps local.db open while the host starts.
    let desktop = local_conn(&dbs.local);

    assert_eq!(
        import(&dbs.host, &dbs.local, ORG, 5).unwrap(),
        moved([2, 1, 2, 1], 1)
    );

    let host = Connection::open(&dbs.host).unwrap();
    let row: (String, String, i64, i64, String, String) = host
        .query_row(
            "SELECT name, tags, continue_agent_session, enabled, typeof(enabled), typeof(tags)
               FROM automations WHERE id = 'a1'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "first".into(),
            "[\"automation\"]".into(),
            1,
            1,
            "integer".into(),
            "text".into()
        )
    );
    let config: String = host
        .query_row(
            "SELECT config FROM automation_triggers WHERE id = 't1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(config, "{\"rrule\":\"FREQ=DAILY\"}");
    assert_eq!(ids(&dbs.host, "automation_runs"), ["r1", "r2"]);
    // Only the copied rows left local.db; the tables stay, and the orphan stays with them.
    for table in [
        "automations",
        "automation_triggers",
        "automation_prompt_versions",
    ] {
        assert_eq!(count(&dbs.local, table), 0, "{table}");
    }
    let left: String = desktop
        .query_row("SELECT id FROM automation_runs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, "orphan");
    assert_eq!(
        marker(&dbs.host).unwrap(),
        r#"{"automations":2,"automation_triggers":1,"automation_runs":2,"automation_prompt_versions":1,"orphans_left":1}"#
    );
    let backup = dbs.local.with_file_name(BACKUP_NAME);
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&backup).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(count(&backup, "automations"), 2);
    assert_eq!(count(&backup, "automation_runs"), 3);
}

#[test]
fn another_organizations_rows_stay_in_local_db() {
    let dbs = dbs();
    seed(&dbs.local);
    let conn = local_conn(&dbs.local);
    add_automation(&conn, "b1", "other-org", "theirs");
    add_run(&conn, "rb", "b1", Some(1000));
    drop(conn);

    assert_eq!(
        import(&dbs.host, &dbs.local, ORG, 5).unwrap(),
        moved([2, 1, 2, 1], 1)
    );

    assert_eq!(ids(&dbs.host, "automations"), ["a1", "a2"]);
    assert_eq!(ids(&dbs.local, "automations"), ["b1"]);
    assert_eq!(ids(&dbs.local, "automation_runs"), ["orphan", "rb"]);
}

#[test]
fn a_second_run_imports_nothing() {
    let dbs = dbs();
    seed(&dbs.local);
    import(&dbs.host, &dbs.local, ORG, 5).unwrap();
    add_automation(&local_conn(&dbs.local), "a3", ORG, "late");

    assert_eq!(import(&dbs.host, &dbs.local, ORG, 6).unwrap(), None);
    assert_eq!(count(&dbs.host, "automations"), 2);
    assert_eq!(ids(&dbs.local, "automations"), ["a3"]);
    // The backup is not made again once the marker is there.
    assert_eq!(
        ids(&dbs.local.with_file_name(BACKUP_NAME), "automations"),
        ["a1", "a2"]
    );
}

#[test]
fn rows_already_in_host_db_are_kept_and_not_copied_twice() {
    let dbs = dbs();
    seed(&dbs.local);
    let host = crate::db::open_read_write(&dbs.host).unwrap();
    add_automation(&host, "a1", ORG, "copied before");
    drop(host);

    assert_eq!(
        import(&dbs.host, &dbs.local, ORG, 5).unwrap(),
        moved([2, 1, 2, 1], 1)
    );
    assert_eq!(count(&dbs.host, "automations"), 2);
    let name: String = Connection::open(&dbs.host)
        .unwrap()
        .query_row("SELECT name FROM automations WHERE id = 'a1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(name, "copied before");
    assert_eq!(count(&dbs.local, "automations"), 0);
}

#[test]
fn a_failed_check_changes_neither_database() {
    let dbs = dbs();
    seed(&dbs.local);
    // Another run already holds a1's 1000 slot, so r1 is left out by the dedup index.
    let host = crate::db::open_read_write(&dbs.host).unwrap();
    add_automation(&host, "a1", ORG, "first");
    add_run(&host, "other", "a1", Some(1000));
    drop(host);

    let error = import(&dbs.host, &dbs.local, ORG, 5).unwrap_err();

    assert!(
        format!("{error:#}").contains("automation_runs"),
        "{error:#}"
    );
    assert_eq!(marker(&dbs.host), None);
    assert_eq!(ids(&dbs.host, "automations"), ["a1"]);
    assert_eq!(ids(&dbs.host, "automation_runs"), ["other"]);
    assert_eq!(count(&dbs.host, "automation_triggers"), 0);
    assert_eq!(count(&dbs.host, "automation_prompt_versions"), 0);
    assert_eq!(count(&dbs.local, "automations"), 2);
    assert_eq!(count(&dbs.local, "automation_runs"), 3);
    assert_eq!(count(&dbs.local, "automation_triggers"), 1);
    assert_eq!(count(&dbs.local, "automation_prompt_versions"), 1);
}

#[test]
fn the_backup_is_made_again_until_the_marker_is_written() {
    let dbs = dbs();
    seed(&dbs.local);
    let host = crate::db::open_read_write(&dbs.host).unwrap();
    add_automation(&host, "a1", ORG, "first");
    add_run(&host, "other", "a1", Some(1000));
    drop(host);
    import(&dbs.host, &dbs.local, ORG, 5).unwrap_err();
    let backup = dbs.local.with_file_name(BACKUP_NAME);
    assert_eq!(ids(&backup, "automations"), ["a1", "a2"]);

    add_automation(&local_conn(&dbs.local), "a3", ORG, "late");
    Connection::open(&dbs.host)
        .unwrap()
        .execute("DELETE FROM automation_runs WHERE id = 'other'", [])
        .unwrap();
    assert_eq!(
        import(&dbs.host, &dbs.local, ORG, 6).unwrap(),
        moved([3, 1, 2, 1], 1)
    );

    assert_eq!(ids(&backup, "automations"), ["a1", "a2", "a3"]);
    let quick: String = Connection::open(&backup)
        .unwrap()
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(quick, "ok");
    assert!(
        !dbs.local
            .with_file_name(format!("{BACKUP_NAME}.partial"))
            .exists()
    );
}

#[test]
fn delete_removes_only_the_given_ids() {
    let dbs = dbs();
    seed(&dbs.local);
    let ids_to_delete: Imported = [
        vec!["a1".into()],
        vec![],
        vec!["r1".into(), "missing".into()],
        vec![],
    ];

    let local = open_local(&dbs.local).unwrap();
    assert_eq!(delete_imported(&local, &ids_to_delete).unwrap(), 2);
    drop(local);

    assert_eq!(ids(&dbs.local, "automation_runs"), ["orphan", "r2"]);
    assert_eq!(ids(&dbs.local, "automations"), ["a2"]);
    // No cascade: a1's trigger and prompt version were not in the list.
    assert_eq!(ids(&dbs.local, "automation_triggers"), ["t1"]);
    assert_eq!(ids(&dbs.local, "automation_prompt_versions"), ["p1"]);
}

#[test]
fn a_local_db_without_automation_tables_only_gets_a_marker() {
    let dbs = dbs();
    std::fs::remove_file(&dbs.local).unwrap();
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", dbs.local.display()));
    }
    Connection::open(&dbs.local)
        .unwrap()
        .execute_batch("CREATE TABLE settings (id integer primary key)")
        .unwrap();

    assert_eq!(
        import(&dbs.host, &dbs.local, ORG, 5).unwrap(),
        moved([0, 0, 0, 0], 0)
    );
    assert!(marker(&dbs.host).is_some());
    assert_eq!(count(&dbs.local, "settings"), 0);
}

#[test]
fn no_local_db_means_no_marker() {
    let dbs = dbs();
    let missing = dbs.local.with_file_name("none.db");

    assert_eq!(import(&dbs.host, &missing, ORG, 5).unwrap(), None);
    assert_eq!(marker(&dbs.host), None);
    assert!(!missing.exists());
}

#[test]
fn the_attach_uri_escapes_the_path() {
    assert_eq!(
        read_only_uri(Path::new("/a b/c?d#e%.db")).unwrap(),
        "file:/a%20b/c%3Fd%23e%25.db?mode=ro"
    );
}

#[test]
fn a_failed_try_is_kept_until_a_later_try_succeeds() {
    let dbs = dbs();
    seed(&dbs.local);
    record_failure(&dbs.host, 5, "could not lock local.db").unwrap();
    let host = crate::db::open_read_write(&dbs.host).unwrap();
    assert_eq!(
        failure(&host).unwrap().as_deref(),
        Some("could not lock local.db")
    );
    assert_eq!(marker(&dbs.host), None);

    assert!(import(&dbs.host, &dbs.local, ORG, 6).unwrap().is_some());
    assert_eq!(failure(&host).unwrap(), None);
}
