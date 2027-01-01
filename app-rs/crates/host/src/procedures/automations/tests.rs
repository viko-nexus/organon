//! Ported from the desktop's automation-store, automation-procedures and dispatcher tests.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::dispatcher::{CallError, HostCaller};
use super::*;

const NOW: &str = "2026-11-18T00:00:33.000Z";
const USER: &str = "user-1";

fn ms(iso: &str) -> i64 {
    crate::js::parse_iso(iso).unwrap_or_else(|| panic!("{iso}"))
}

fn daily_9_wib() -> Value {
    json!({
        "kind": "schedule",
        "rrule": "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
        "dtstart": "2026-11-01T02:00:00.000Z",
        "timezone": "Asia/Jakarta",
    })
}

pub(super) struct Db {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
}

/// A migrated `host.db` in a temporary folder.
pub(super) fn host_db() -> Db {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("host.db");
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("host-migrations");
    crate::migrate::migrate(&path, &migrations, None, 1).unwrap();
    Db { _dir: dir, path }
}

fn env_at(db: &Db, now: i64) -> Env {
    Env {
        db: db.path.clone(),
        now,
        identity: Some(Identity {
            organization_id: "org-1".into(),
            user_id: USER.into(),
        }),
        user_name: "Local User".into(),
        dispatch: None,
    }
}

fn block<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn call(env: &Env, path: &str, input: Value) -> Result<Output, Fail> {
    block(handle(env, path, input))
}

fn json_of(env: &Env, path: &str, input: Value) -> Value {
    match call(env, path, input) {
        Ok(output) => output.json_value(),
        Err(fail) => panic!("{path}: {fail:?}"),
    }
}

fn code_of(env: &Env, path: &str, input: Value) -> &'static str {
    match call(env, path, input) {
        Ok(_) => panic!("{path} answered"),
        Err(fail) => fail.code,
    }
}

fn sql(db: &Db, statement: &str) {
    rusqlite::Connection::open(&db.path)
        .unwrap()
        .execute_batch(statement)
        .unwrap();
}

fn count(db: &Db, query: &str) -> i64 {
    rusqlite::Connection::open(&db.path)
        .unwrap()
        .query_row(query, [], |r| r.get(0))
        .unwrap()
}

#[test]
fn create_from_the_form_shape_then_list_and_get_it() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let output = call(
        &env,
        "automation.create",
        json!({
            "name": "Nightly review",
            "prompt": "Review open PRs",
            "agent": "claude",
            "targetHostId": "machine-1",
            "v2ProjectId": null,
            "rrule": "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
            "timezone": "Asia/Jakarta",
        }),
    )
    .unwrap();
    let Output::Value {
        json: created,
        meta,
    } = output
    else {
        panic!("no value");
    };
    assert_eq!(created["ownerUserId"], USER);
    assert_eq!(created["targetHostId"], "machine-1");
    assert_eq!(created["cloudWorkspaceId"], Value::Null);
    assert_eq!(created["timezone"], "Asia/Jakarta");
    assert_eq!(created["nextRunAt"], "2026-11-18T02:00:00.000Z");
    assert_eq!(created["scheduleText"], "Daily at 9:00 AM");
    assert_eq!(created["prompt"], "Review open PRs");
    // The seconds of the moment it was saved are dropped.
    assert_eq!(created["dtstart"], "2026-11-18T00:00:00.000Z");
    for key in ["createdAt", "updatedAt", "nextRunAt", "dtstart"] {
        assert_eq!(meta.get(key), Some(&json!(["Date"])), "{key}");
    }
    assert!(!meta.contains_key("archivedAt"));

    let id = created["id"].as_str().unwrap().to_owned();
    let Output::Value { json: list, meta } = call(&env, "automation.list", Value::Null).unwrap()
    else {
        panic!("no list");
    };
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    assert_eq!(list[0]["id"], id.as_str());
    assert_eq!(list[0]["triggerCount"], 1);
    assert!(list[0].get("prompt").is_none());
    assert_eq!(meta.get("0.createdAt"), Some(&json!(["Date"])));

    let detail = json_of(&env, "automation.get", json!({ "id": id }));
    let triggers = detail["triggers"].as_array().unwrap();
    assert_eq!(triggers.len(), 1);
    assert_eq!(triggers[0]["kind"], "schedule");
    assert_eq!(
        triggers[0]["config"]["rrule"],
        "FREQ=DAILY;BYHOUR=9;BYMINUTE=0"
    );
    assert_eq!(triggers[0]["nextRunAt"], "2026-11-18T02:00:00.000Z");
    assert_eq!(triggers[0]["connectionId"], Value::Null);
    assert_eq!(
        json_of(&env, "automation.getPrompt", json!({ "id": id })),
        json!({ "id": id, "prompt": "Review open PRs" })
    );
    // The first version was recorded for the local user.
    assert_eq!(
        count(
            &db,
            "select count(*) from automation_prompt_versions where author_user_id = 'user-1'"
        ),
        1
    );
}

#[test]
fn the_editor_saves_the_whole_draft_and_pause_archive_delete_follow_the_cloud() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let created = json_of(
        &env,
        "automation.create",
        json!({ "name": "Untitled", "prompt": "", "agent": "claude", "triggers": [] }),
    );
    assert_eq!(created["nextRunAt"], Value::Null);
    // An untitled automation with no prompt records no version.
    assert_eq!(
        count(&db, "select count(*) from automation_prompt_versions"),
        0
    );
    let id = created["id"].as_str().unwrap().to_owned();

    let saved = json_of(
        &env,
        "automation.update",
        json!({
            "id": id,
            "name": "Dependency check",
            "prompt": "Check outdated dependencies",
            "tags": ["automation", "Deps "],
            "reuseWorkspace": true,
            "machineSize": null,
            "triggers": [{ "config": daily_9_wib() }],
        }),
    );
    assert_eq!(saved["name"], "Dependency check");
    assert_eq!(saved["tags"], json!(["automation", "deps"]));
    assert_eq!(saved["reuseWorkspace"], true);
    assert_eq!(saved["triggerCount"], 1);

    let paused = json_of(
        &env,
        "automation.setEnabled",
        json!({ "id": id, "enabled": false }),
    );
    assert_eq!(paused["enabled"], false);
    assert_eq!(
        json_of(&env, "automation.archive", json!({ "id": id })),
        json!({ "ok": true })
    );
    assert_eq!(json_of(&env, "automation.list", json!({})), json!([]));
    assert_eq!(
        json_of(&env, "automation.list", json!({ "archived": true }))
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        code_of(
            &env,
            "automation.setEnabled",
            json!({ "id": id, "enabled": true })
        ),
        "PRECONDITION_FAILED"
    );
    json_of(&env, "automation.deleteArchived", json!({ "id": id }));
    assert_eq!(
        code_of(&env, "automation.get", json!({ "id": id })),
        "NOT_FOUND"
    );
    assert_eq!(count(&db, "select count(*) from automation_triggers"), 0);
}

#[test]
fn delete_needs_archive_first_and_unarchive_keeps_it_paused() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let id = json_of(
        &env,
        "automation.create",
        json!({ "name": "A", "prompt": "p", "agent": "claude", "triggers": [] }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let fail = call(&env, "automation.deleteArchived", json!({ "id": id })).unwrap_err();
    assert_eq!(fail.code, "PRECONDITION_FAILED");
    assert_eq!(
        fail.message,
        "Archive this automation before you delete it."
    );
    json_of(&env, "automation.delete", json!({ "id": id }));
    json_of(&env, "automation.unarchive", json!({ "id": id }));
    let back = json_of(&env, "automation.get", json!({ "id": id }));
    assert_eq!(back["archivedAt"], Value::Null);
    assert_eq!(back["enabled"], false);
}

#[test]
fn update_keeps_the_next_run_on_a_rename_and_recomputes_it_when_the_recurrence_moves() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let created = json_of(
        &env,
        "automation.create",
        json!({ "name": "A", "prompt": "p", "agent": "claude", "triggers": [{ "config": daily_9_wib() }] }),
    );
    let id = created["id"].as_str().unwrap().to_owned();
    let trigger = json_of(&env, "automation.get", json!({ "id": id }))["triggers"][0].clone();
    // A stored next run the recurrence would not give: kept across a rename.
    sql(&db, "update automation_triggers set next_run_at = 42");
    let renamed = json_of(
        &env,
        "automation.update",
        json!({ "id": id, "name": "B", "triggers": [{ "id": trigger["id"], "config": daily_9_wib() }] }),
    );
    assert_eq!(renamed["nextRunAt"], "1970-01-01T00:00:00.042Z");
    let mut moved = daily_9_wib();
    moved["rrule"] = json!("FREQ=DAILY;BYHOUR=10;BYMINUTE=0");
    let recomputed = json_of(
        &env,
        "automation.update",
        json!({ "id": id, "triggers": [{ "id": trigger["id"], "config": moved }] }),
    );
    assert_eq!(recomputed["nextRunAt"], "2026-11-18T03:00:00.000Z");
    // The row kept its id.
    assert_eq!(
        json_of(&env, "automation.get", json!({ "id": id }))["triggers"][0]["id"],
        trigger["id"]
    );
    // The `rrule` shorthand keeps the first schedule's row too.
    json_of(
        &env,
        "automation.update",
        json!({ "id": id, "rrule": "FREQ=HOURLY", "timezone": "UTC" }),
    );
    let after = json_of(&env, "automation.get", json!({ "id": id }));
    assert_eq!(after["triggers"][0]["id"], trigger["id"]);
    assert_eq!(after["rrule"], "FREQ=HOURLY");
}

#[test]
fn prompt_versions_fold_within_ten_minutes_list_show_and_restore() {
    let db = host_db();
    let mut env = env_at(&db, ms(NOW));
    let id = json_of(
        &env,
        "automation.create",
        json!({ "name": "Nightly", "prompt": "Review open PRs", "agent": "claude", "triggers": [] }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    json_of(
        &env,
        "automation.setPrompt",
        json!({ "id": id, "prompt": "Second" }),
    );
    // Same window: one version, holding the last content.
    let versions = json_of(
        &env,
        "automation.versions.list",
        json!({ "automationId": id }),
    );
    assert_eq!(versions.as_array().map(Vec::len), Some(1));
    assert_eq!(versions[0]["source"], "human");
    assert_eq!(versions[0]["authorName"], "Local User");
    assert_eq!(versions[0]["authorImage"], Value::Null);
    assert_eq!(versions[0]["contentHash"], store::prompt_hash("Second"));
    let first = versions[0]["id"].clone();

    env.now += 11 * 60_000;
    json_of(
        &env,
        "automation.setPrompt",
        json!({ "id": id, "prompt": "Other" }),
    );
    let restored = json_of(
        &env,
        "automation.versions.restore",
        json!({ "versionId": first }),
    );
    assert_eq!(restored["restoredFromVersionId"], first);
    assert_eq!(restored["source"], "restore");
    assert_eq!(
        json_of(&env, "automation.getPrompt", json!({ "id": id }))["prompt"],
        "Second"
    );
    assert_eq!(
        json_of(
            &env,
            "automation.versions.getContent",
            json!({ "versionId": first })
        )["content"],
        "Second"
    );
    // A restore is its own version, even in the same window as an edit.
    assert_eq!(
        json_of(
            &env,
            "automation.versions.list",
            json!({ "automationId": id })
        )
        .as_array()
        .map(Vec::len),
        Some(3)
    );
    assert_eq!(
        code_of(
            &env,
            "automation.versions.getContent",
            json!({ "versionId": "nope" })
        ),
        "NOT_FOUND"
    );
}

#[test]
fn resuming_recomputes_the_next_run_from_now() {
    let db = host_db();
    let mut env = env_at(&db, ms(NOW));
    let id = json_of(
        &env,
        "automation.create",
        json!({ "name": "A", "prompt": "p", "agent": "claude", "triggers": [{ "config": daily_9_wib() }] }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    json_of(
        &env,
        "automation.setEnabled",
        json!({ "id": id, "enabled": false }),
    );
    env.now = ms("2026-11-25T05:00:00.000Z");
    let resumed = json_of(
        &env,
        "automation.setEnabled",
        json!({ "id": id, "enabled": true }),
    );
    assert_eq!(resumed["nextRunAt"], "2026-11-26T02:00:00.000Z");
}

#[test]
fn groups_are_reused_whatever_their_case() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let a = json_of(
        &env,
        "automation.create",
        json!({ "name": "A", "prompt": "p", "agent": "claude", "triggers": [], "group": "  Daily   Jobs " }),
    );
    assert_eq!(a["group"], "Daily Jobs");
    let b = json_of(
        &env,
        "automation.create",
        json!({ "name": "B", "prompt": "p", "agent": "claude", "triggers": [] }),
    );
    let set = json_of(
        &env,
        "automation.setGroup",
        json!({ "id": b["id"], "group": "daily jobs" }),
    );
    assert_eq!(set, json!({ "id": b["id"], "group": "Daily Jobs" }));
    let cleared = json_of(
        &env,
        "automation.setGroup",
        json!({ "id": b["id"], "group": " " }),
    );
    assert_eq!(cleared["group"], Value::Null);
}

#[test]
fn list_filters_by_name_and_reports_the_soonest_schedule() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let mut hourly = daily_9_wib();
    hourly["rrule"] = json!("FREQ=HOURLY");
    json_of(
        &env,
        "automation.create",
        json!({ "name": "Nightly Review", "prompt": "p", "agent": "claude",
                "triggers": [{ "config": daily_9_wib() }, { "config": hourly }] }),
    );
    json_of(
        &env,
        "automation.create",
        json!({ "name": "Other", "prompt": "p", "agent": "claude", "triggers": [] }),
    );
    let found = json_of(&env, "automation.list", json!({ "name": " review " }));
    assert_eq!(found.as_array().map(Vec::len), Some(1));
    assert_eq!(found[0]["rrule"], "FREQ=HOURLY");
    assert_eq!(found[0]["nextRunAt"], "2026-11-18T01:00:00.000Z");
    assert_eq!(found[0]["scheduleText"], "Hourly");
}

#[test]
fn refuses_event_triggers_and_bad_input_with_bad_request() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let base = json!({ "name": "x", "prompt": "y", "agent": "claude" });
    let with = |extra: Value| {
        let mut input = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        input
    };
    let webhook = call(
        &env,
        "automation.create",
        with(json!({ "triggers": [{ "config": { "kind": "webhook" } }] })),
    )
    .unwrap_err();
    assert_eq!(webhook.code, "BAD_REQUEST");
    assert_eq!(
        webhook.message,
        "webhook triggers are not available in Organon"
    );
    // Nothing of the refused create was kept.
    assert_eq!(count(&db, "select count(*) from automations"), 0);
    let missing = call(&env, "automation.create", base.clone()).unwrap_err();
    assert_eq!(
        missing.message,
        "Provide either a trigger set or a schedule"
    );
    let no_zone = call(
        &env,
        "automation.create",
        with(json!({ "rrule": "FREQ=DAILY" })),
    )
    .unwrap_err();
    assert_eq!(no_zone.message, "A schedule needs a timezone");
    assert_eq!(
        code_of(
            &env,
            "automation.create",
            with(json!({ "rrule": "FREQ=DAILY", "timezone": "Mars/Olympus" }))
        ),
        "BAD_REQUEST"
    );
    let mut bad_rule = daily_9_wib();
    bad_rule["rrule"] = json!("NOPE");
    let invalid = call(
        &env,
        "automation.create",
        with(json!({ "triggers": [{ "config": bad_rule }] })),
    )
    .unwrap_err();
    assert_eq!(invalid.message, "Invalid schedule: NOPE");
    assert_eq!(
        code_of(
            &env,
            "automation.create",
            with(json!({ "name": "", "triggers": [] }))
        ),
        "BAD_REQUEST"
    );
    assert_eq!(
        code_of(&env, "automation.get", json!({ "id": "missing" })),
        "NOT_FOUND"
    );
    assert_eq!(code_of(&env, "automation.get", json!({})), "BAD_REQUEST");
}

fn insert_run(
    db: &Db,
    id: &str,
    automation: &str,
    created_at: i64,
    status: &str,
    scheduled_for: Option<i64>,
) {
    rusqlite::Connection::open(&db.path)
        .unwrap()
        .execute(
            "insert into automation_runs (id, automation_id, title, status, created_at, scheduled_for)
             values (?1, ?2, 'run', ?3, ?4, ?5)",
            rusqlite::params![id, automation, status, created_at, scheduled_for],
        )
        .unwrap();
}

#[test]
fn run_history_pages_newest_first_and_filters_failed_and_missed_runs() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let create = |name: &str| {
        json_of(
            &env,
            "automation.create",
            json!({ "name": name, "prompt": "p", "agent": "claude", "triggers": [] }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (a, b) = (create("A"), create("B"));
    let hour = 3_600_000;
    let now = ms(NOW);
    insert_run(
        &db,
        "r1",
        &a,
        now - 3 * hour,
        "dispatched",
        Some(now - 3 * hour),
    );
    insert_run(
        &db,
        "r2",
        &a,
        now - 2 * hour,
        "dispatch_failed",
        Some(now - 2 * hour),
    );
    insert_run(
        &db,
        "r3",
        &a,
        now - hour,
        "skipped_offline",
        Some(now - hour),
    );
    insert_run(&db, "r4", &b, now - 4 * hour, "dispatched", None);

    let Output::Value { json: first, meta } =
        call(&env, "automation.listOrgRuns", json!({ "limit": 2 })).unwrap()
    else {
        panic!("no page");
    };
    let ids = |page: &Value| -> Vec<String> {
        page["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids(&first), ["r3", "r2"]);
    assert_eq!(first["runs"][0]["automationName"], "A");
    assert_eq!(first["runs"][0]["canRetry"], true);
    assert_eq!(first["runs"][0]["hasPayload"], false);
    assert_eq!(meta.get("runs.0.createdAt"), Some(&json!(["Date"])));
    let second = json_of(
        &env,
        "automation.listOrgRuns",
        json!({ "limit": 2, "cursor": first["nextCursor"] }),
    );
    assert_eq!(ids(&second), ["r1", "r4"]);
    assert_eq!(second["nextCursor"], Value::Null);

    let failed = json_of(
        &env,
        "automation.listOrgRuns",
        json!({ "status": "failed" }),
    );
    assert_eq!(ids(&failed), ["r2"]);
    let missed = json_of(
        &env,
        "automation.listOrgRuns",
        json!({ "status": "missed", "automationId": a }),
    );
    assert_eq!(ids(&missed), ["r3"]);
    let mine = json_of(&env, "automation.listOrgRuns", json!({ "scope": "mine" }));
    assert_eq!(mine["runs"].as_array().map(Vec::len), Some(4));

    let latest = json_of(&env, "automation.latestRuns", Value::Null);
    let by_automation: std::collections::BTreeMap<String, String> = latest
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["automationId"].as_str().unwrap().to_owned(),
                r["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        by_automation.get(&a).map(String::as_str),
        Some("skipped_offline")
    );
    assert_eq!(
        by_automation.get(&b).map(String::as_str),
        Some("dispatched")
    );

    let stats = json_of(&env, "automation.orgRunStats", Value::Null);
    assert_eq!(stats["succeeded"], 2);
    assert_eq!(stats["failed"], 1);
    assert_eq!(stats["missed"], 1);
    let buckets = stats["buckets"].as_array().unwrap();
    assert_eq!(buckets.len(), 28);
    assert_eq!(buckets.iter().map(|b| b.as_i64().unwrap()).sum::<i64>(), 4);

    let history = json_of(&env, "automation.listRuns", json!({ "automationId": a }));
    assert_eq!(history.as_array().map(Vec::len), Some(3));
    assert_eq!(history[0]["eventId"], Value::Null);
    assert_eq!(
        code_of(
            &env,
            "automation.listRuns",
            json!({ "automationId": "missing" })
        ),
        "NOT_FOUND"
    );
    // Archived automations leave the org list but keep their own history.
    json_of(&env, "automation.archive", json!({ "id": a }));
    assert_eq!(
        ids(&json_of(&env, "automation.listOrgRuns", Value::Null)),
        ["r4"]
    );
}

#[test]
fn validate_rrule_previews_the_next_five_runs() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    let Output::Value {
        json: preview,
        meta,
    } = call(
        &env,
        "automation.validateRrule",
        json!({ "rrule": "FREQ=DAILY;BYHOUR=9;BYMINUTE=0", "timezone": "Asia/Jakarta" }),
    )
    .unwrap()
    else {
        panic!("no preview");
    };
    assert_eq!(preview["nextRuns"].as_array().map(Vec::len), Some(5));
    assert_eq!(preview["nextRunAt"], "2026-11-18T02:00:00.000Z");
    assert_eq!(preview["nextRuns"][4], "2026-11-22T02:00:00.000Z");
    assert_eq!(meta.get("nextRuns.4"), Some(&json!(["Date"])));
    assert_eq!(
        code_of(
            &env,
            "automation.validateRrule",
            json!({ "rrule": "NOPE", "timezone": "UTC" })
        ),
        "BAD_REQUEST"
    );
}

#[test]
fn run_payload_is_empty_for_schedule_runs() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    assert_eq!(
        json_of(
            &env,
            "automation.runPayload",
            json!({ "runId": "5b1f7a0e-8c1d-4f7a-9b1e-2d3c4b5a6f70" })
        ),
        json!({ "payload": null, "provider": null, "receivedAt": null })
    );
    assert_eq!(
        code_of(&env, "automation.runPayload", json!({ "runId": "nope" })),
        "BAD_REQUEST"
    );
}

#[test]
fn superjson_undefined_drops_the_key() {
    let call = Call {
        path: "automation.update".into(),
        input: Some(json!({
            "json": { "id": "a", "group": null, "triggers": [{ "id": null, "config": {} }] },
            "meta": { "values": { "group": ["undefined"], "triggers.0.id": ["undefined"], "dtstart": ["Date"] }, "v": 1 },
        })),
    };
    assert_eq!(
        input(&call),
        json!({ "id": "a", "triggers": [{ "config": {} }] })
    );
}

#[test]
fn relayed_callers_are_refused() {
    let db = host_db();
    let ctx = super::super::tests::ctx(&[("HOST_DB_PATH", db.path.to_str().unwrap())]);
    for path in QUERIES
        .iter()
        .chain(MUTATIONS.iter())
        .chain(SCHEDULER.iter())
    {
        let procedure = super::super::lookup(path, &ctx).unwrap_or_else(|| panic!("{path}"));
        assert!(procedure.protected, "{path}");
        assert_eq!(
            super::super::is_mutation(path),
            !QUERIES.contains(path),
            "{path}"
        );
        let caller = Caller {
            relayed: true,
            ..Caller::default()
        };
        let answer = block((procedure.run)(
            ctx.clone(),
            Call {
                path: (*path).into(),
                input: Some(json!({ "json": { "id": "a" } })),
            },
            caller,
        ));
        let Answer::Error(shape, _) = answer else {
            panic!("{path} answered a relayed caller");
        };
        assert_eq!(shape["data"]["code"], "FORBIDDEN", "{path}");
    }
    let host_list = super::super::lookup("host.list", &ctx).unwrap();
    let answer = block((host_list.run)(
        ctx.clone(),
        Call {
            path: "host.list".into(),
            input: None,
        },
        Caller {
            relayed: true,
            ..Caller::default()
        },
    ));
    assert!(matches!(answer, Answer::Error(shape, _) if shape["data"]["code"] == "FORBIDDEN"));
}

#[test]
fn host_list_names_this_machine_for_its_organization() {
    let ctx = super::super::tests::ctx(&[
        ("ORGANIZATION_ID", "org-1"),
        ("HOST_CLIENT_ID", "machine-1"),
    ]);
    let list = |org: &str| {
        block(super::super::host_info::list(
            ctx.clone(),
            Call {
                path: "host.list".into(),
                input: Some(json!({ "json": { "organizationId": org } })),
            },
            Caller::default(),
        ))
    };
    let Answer::Value(output) = list("org-1") else {
        panic!("no list");
    };
    let hosts = output.json_value();
    assert_eq!(hosts[0]["id"], "machine-1");
    assert_eq!(hosts[0]["online"], true);
    assert_eq!(hosts[0]["organizationId"], "org-1");
    assert!(
        matches!(list("org-2"), Answer::Error(shape, _) if shape["data"]["code"] == "FORBIDDEN")
    );
}

/// A query goes as GET with its input in the query string and the secret as a bearer token; a
/// stub on a loopback port answers it.
#[tokio::test]
async fn the_loopback_caller_sends_a_query_as_get() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stub = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            socket.read_exact(&mut byte).await.unwrap();
            head.push(byte[0]);
        }
        let body = r#"{"result":{"data":{"json":[{"id":"a-1"}]}}}"#;
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(head).unwrap()
    });
    let caller = dispatcher::Loopback {
        port,
        secret: "test-secret".into(),
    };
    let answer = caller
        .call("automation.list", false, json!({ "archived": true }))
        .await
        .unwrap();
    assert_eq!(answer, json!([{ "id": "a-1" }]));
    let head = stub.await.unwrap();
    let line = head.lines().next().unwrap();
    let query = line
        .strip_prefix("GET /trpc/automation.list?input=")
        .and_then(|rest| rest.strip_suffix(" HTTP/1.1"))
        .unwrap_or_else(|| panic!("{line}"));
    let input: Value = serde_json::from_str(
        &percent_encoding::percent_decode_str(query)
            .decode_utf8()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(input, json!({ "json": { "archived": true } }));
    assert!(
        head.lines()
            .any(|l| l.eq_ignore_ascii_case("authorization: Bearer test-secret"))
    );
}

/// A host that answers from a script and records what it was asked.
#[derive(Default)]
pub(super) struct FakeHost {
    pub calls: Mutex<Vec<(String, Value)>>,
    pub chat_supported: bool,
    /// Procedures that fail, with the error they answer, once each.
    pub failures: Mutex<Vec<(String, CallError)>>,
}

impl HostCaller for FakeHost {
    fn call(
        &self,
        procedure: &str,
        _mutation: bool,
        input: Value,
    ) -> BoxFuture<'static, Result<Value, CallError>> {
        self.calls
            .lock()
            .unwrap()
            .push((procedure.to_owned(), input.clone()));
        let mut failures = self.failures.lock().unwrap();
        let failure = failures
            .iter()
            .position(|(p, _)| p == procedure)
            .map(|i| failures.remove(i).1);
        let supported = self.chat_supported;
        let count = self.calls.lock().unwrap().len();
        let procedure = procedure.to_owned();
        Box::pin(async move {
            if let Some(error) = failure {
                return Err(error);
            }
            Ok(match procedure.as_str() {
                "agents.run" => json!({ "sessionId": "terminal-1" }),
                "sessions.capabilities" => json!({ "supported": supported }),
                "sessions.create" => json!({ "sessionId": "chat-1", "terminalId": "terminal-2" }),
                "panes.newTab" => json!({}),
                _ => json!({ "workspace": { "id": format!("workspace-{count}") } }),
            })
        })
    }
}

impl FakeHost {
    pub(super) fn procedures(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|(p, _)| p.clone())
            .collect()
    }

    fn input_of(&self, procedure: &str) -> Value {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .find(|(p, _)| p == procedure)
            .map(|(_, input)| input.clone())
            .unwrap_or(Value::Null)
    }
}

pub(super) fn fixed_now() -> i64 {
    ms(NOW)
}

pub(super) fn dispatch_env(db: &Db, host: Option<Arc<FakeHost>>, chat: bool) -> dispatcher::Env {
    dispatcher::Env {
        db: db.path.clone(),
        host: host.map(|h| h as Arc<dyn HostCaller>),
        host_id: "machine-1".into(),
        chat_enabled: chat,
        now: Arc::new(fixed_now),
        runs_changed: Arc::new(|| {}),
    }
}

fn automation(db: &Db, fields: Value) -> store::Automation {
    let env = env_at(db, ms(NOW));
    let mut input = json!({ "name": "Nightly review", "prompt": "Review open PRs", "agent": "claude", "triggers": [] });
    for (k, v) in fields.as_object().unwrap() {
        input[k] = v.clone();
    }
    let id = json_of(&env, "automation.create", input)["id"]
        .as_str()
        .unwrap()
        .to_owned();
    block(with_db(db.path.clone(), false, move |c| store::get(c, &id))).unwrap()
}

fn run_row(
    db: &Db,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    rusqlite::Connection::open(&db.path)
        .unwrap()
        .query_row(
            "select status, v2_workspace_id, session_kind, terminal_session_id, error_code from automation_runs",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap()
}

fn cause() -> Cause {
    Cause {
        trigger_id: None,
        scheduled_for: ms(NOW),
    }
}

#[test]
fn dispatch_creates_a_branch_workspace_and_starts_the_agent_in_a_terminal() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let env = dispatch_env(&db, Some(host.clone()), false);
    let record = automation(
        &db,
        json!({ "v2ProjectId": "project-1", "tags": ["automation"] }),
    );
    let outcome = block(dispatcher::dispatch(&env, &record, &cause()));
    assert!(matches!(outcome, Outcome::Dispatched { .. }), "{outcome:?}");
    assert_eq!(host.procedures(), ["workspaces.create", "agents.run"]);
    let create = host.input_of("workspaces.create");
    assert_eq!(create["projectId"], "project-1");
    assert_eq!(create["branch"], "nightly-review-2026-11-18-00-00-33");
    assert_eq!(create["tags"], json!(["automation"]));
    let prompt = host.input_of("agents.run")["prompt"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        prompt.starts_with("<automation_trigger_info>\n{\n  \"automationId\""),
        "{prompt}"
    );
    assert!(
        prompt.contains("<timestamp>Wed, 18 Nov 2026 00:00:33 GMT</timestamp>"),
        "{prompt}"
    );
    assert!(prompt.ends_with("\n\nReview open PRs"));
    assert_eq!(
        run_row(&db),
        (
            "dispatched".into(),
            Some("workspace-1".into()),
            Some("terminal".into()),
            Some("terminal-1".into()),
            None
        )
    );
}

#[test]
fn dispatch_without_a_project_opens_a_session_workspace() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let env = dispatch_env(&db, Some(host.clone()), false);
    let record = automation(&db, json!({}));
    block(dispatcher::dispatch(&env, &record, &cause()));
    assert_eq!(
        host.procedures(),
        ["workspaces.createSession", "agents.run"]
    );
}

#[test]
fn with_chat_on_a_chat_capable_agent_gets_a_chat_in_a_new_tab() {
    let db = host_db();
    let host = Arc::new(FakeHost {
        chat_supported: true,
        ..FakeHost::default()
    });
    let env = dispatch_env(&db, Some(host.clone()), true);
    let record = automation(&db, json!({}));
    block(dispatcher::dispatch(&env, &record, &cause()));
    assert_eq!(
        host.procedures(),
        [
            "workspaces.createSession",
            "sessions.capabilities",
            "sessions.create",
            "panes.newTab"
        ]
    );
    let (status, _, kind, terminal, _) = run_row(&db);
    assert_eq!(
        (status.as_str(), kind.as_deref(), terminal.as_deref()),
        ("dispatched", Some("chat"), Some("terminal-2"))
    );
}

#[test]
fn dispatch_refuses_an_empty_prompt_and_a_stopped_host_without_calling_it() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let env = dispatch_env(&db, Some(host.clone()), false);
    let empty = automation(&db, json!({ "prompt": "  " }));
    let outcome = block(dispatcher::dispatch(&env, &empty, &cause()));
    assert!(matches!(
        outcome,
        Outcome::Failed {
            status: "dispatch_failed",
            error_code: Some("no_instructions"),
            ..
        }
    ));
    let offline = dispatch_env(&db, None, false);
    let ready = automation(&db, json!({}));
    let outcome = block(dispatcher::dispatch(&offline, &ready, &cause()));
    assert!(matches!(
        outcome,
        Outcome::Failed {
            status: "skipped_offline",
            error_code: Some("host_offline"),
            ..
        }
    ));
    assert!(host.procedures().is_empty());
}

#[test]
fn a_second_run_for_the_same_time_is_a_conflict() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let env = dispatch_env(&db, Some(host), false);
    let record = automation(&db, json!({}));
    assert!(matches!(
        block(dispatcher::dispatch(&env, &record, &cause())),
        Outcome::Dispatched { .. }
    ));
    assert_eq!(
        block(dispatcher::dispatch(&env, &record, &cause())),
        Outcome::Conflict
    );
}

#[test]
fn a_pinned_workspace_that_is_gone_is_replaced_and_the_new_one_pinned() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    host.failures.lock().unwrap().push((
        "agents.run".into(),
        CallError {
            status: 404,
            code: Some("NOT_FOUND".into()),
            message: "Workspace not found: pinned-1".into(),
        },
    ));
    let env = dispatch_env(&db, Some(host.clone()), false);
    let record = automation(
        &db,
        json!({ "v2WorkspaceId": "pinned-1", "reuseWorkspace": true }),
    );
    let outcome = block(dispatcher::dispatch(&env, &record, &cause()));
    assert!(matches!(outcome, Outcome::Dispatched { .. }), "{outcome:?}");
    assert_eq!(
        host.procedures(),
        ["agents.run", "workspaces.createSession", "agents.run"]
    );
    let pinned = block(with_db(db.path.clone(), false, move |c| {
        store::get(c, &record.id)
    }))
    .unwrap();
    assert_eq!(pinned.v2_workspace_id.as_deref(), Some("workspace-2"));
}

#[test]
fn continuing_a_session_passes_the_last_runs_terminal_in_the_pinned_workspace() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let env = dispatch_env(&db, Some(host.clone()), false);
    let record = automation(
        &db,
        json!({ "v2WorkspaceId": "pinned-1", "continueAgentSession": true }),
    );
    sql(
        &db,
        &format!(
            "insert into automation_runs (id, automation_id, title, status, created_at, v2_workspace_id, terminal_session_id)
             values ('old', '{}', 'run', 'dispatched', 1, 'pinned-1', 'terminal-old')",
            record.id
        ),
    );
    block(dispatcher::dispatch(&env, &record, &cause()));
    assert_eq!(
        host.input_of("agents.run")["continueTerminalId"],
        "terminal-old"
    );
    assert_eq!(host.input_of("agents.run")["workspaceId"], "pinned-1");
}

#[test]
fn a_host_failure_settles_the_run_as_failed_with_a_code_when_it_has_one() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    host.failures.lock().unwrap().push((
        "agents.run".into(),
        CallError {
            status: 400,
            code: Some("BAD_REQUEST".into()),
            message: "No host agent config matching \"nope\"".into(),
        },
    ));
    let env = dispatch_env(&db, Some(host), false);
    let record = automation(&db, json!({}));
    let outcome = block(dispatcher::dispatch(&env, &record, &cause()));
    assert!(
        matches!(
            outcome,
            Outcome::Failed {
                status: "dispatch_failed",
                error_code: Some("agent_not_found"),
                ..
            }
        ),
        "{outcome:?}"
    );
    let (status, workspace, _, _, code) = run_row(&db);
    assert_eq!(status, "dispatch_failed");
    assert_eq!(workspace.as_deref(), Some("workspace-1"));
    assert_eq!(code.as_deref(), Some("agent_not_found"));
}

#[test]
fn run_now_answers_as_the_desktop_did() {
    let db = host_db();
    let host = Arc::new(FakeHost::default());
    let mut env = env_at(&db, ms(NOW));
    env.dispatch = Some(dispatch_env(&db, Some(host), false));
    let create = |env: &Env, name: &str, prompt: &str| {
        json_of(
            env,
            "automation.create",
            json!({ "name": name, "prompt": prompt, "agent": "claude", "triggers": [] }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let ready = create(&env, "Ready", "Do it");
    let empty = create(&env, "Empty", "");
    let started = json_of(&env, "automation.runNow", json!({ "id": ready }));
    assert_eq!(started["automationId"], ready.as_str());
    let run = json_of(&env, "automation.listOrgRuns", json!({}))["runs"][0].clone();
    assert_eq!(run["id"], started["runId"]);
    assert_eq!(run["status"], "dispatched");
    assert_eq!(
        code_of(&env, "automation.runNow", json!({ "id": ready })),
        "CONFLICT"
    );
    let fail = call(&env, "automation.runNow", json!({ "id": empty })).unwrap_err();
    assert_eq!(
        (fail.code, fail.automation_error_code),
        ("PRECONDITION_FAILED", Some("no_instructions"))
    );
    env.now += 60_000;
    env.dispatch = Some(dispatch_env(&db, None, false));
    let offline = call(&env, "automation.runNow", json!({ "id": ready })).unwrap_err();
    assert_eq!(
        (offline.code, offline.automation_error_code),
        ("PRECONDITION_FAILED", Some("host_offline"))
    );
    json_of(&env, "automation.archive", json!({ "id": ready }));
    assert_eq!(
        code_of(&env, "automation.runNow", json!({ "id": ready })),
        "PRECONDITION_FAILED"
    );
}

#[test]
fn an_automation_branch_name_is_a_git_branch() {
    let at = ms("2027-01-01T09:05:07.000Z");
    assert_eq!(
        dispatcher::branch_name("Nightly Review!", at),
        "nightly-review-2027-01-01-09-05-07"
    );
    assert_eq!(
        dispatcher::branch_name("???", at),
        "automation-2027-01-01-09-05-07"
    );
    assert_eq!(
        dispatcher::branch_name("A very long automation name that goes on and on", at),
        "a-very-long-automation-name-th-2027-01-01-09-05-07"
    );
}

#[test]
fn list_says_so_while_the_move_from_local_db_has_failed() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    sql(
        &db,
        "insert into host_imports (name, imported_at, counts_json) \
         values ('automations.failed', 1, '{\"error\":\"could not lock local.db\"}')",
    );
    let Err(fail) = call(&env, "automation.list", Value::Null) else {
        panic!("listed");
    };
    assert_eq!(fail.code, "PRECONDITION_FAILED");
    assert!(
        fail.message.contains("could not lock local.db"),
        "{}",
        fail.message
    );
    sql(&db, "delete from host_imports");
    assert_eq!(json_of(&env, "automation.list", Value::Null), json!([]));
}

/// rrule.js saves `BYHOUR=25` (it reads no problem in it); the Rust crate refuses it.
#[test]
fn schedules_this_host_cannot_read_are_reported() {
    let db = host_db();
    let env = env_at(&db, ms(NOW));
    json_of(
        &env,
        "automation.create",
        json!({ "name": "Readable", "prompt": "p", "agent": "claude",
                "rrule": "FREQ=DAILY;BYHOUR=9;BYMINUTE=0", "timezone": "UTC" }),
    );
    let unreadable = json_of(
        &env,
        "automation.create",
        json!({ "name": "Unreadable", "prompt": "p", "agent": "claude",
                "rrule": "FREQ=DAILY;BYHOUR=9;BYMINUTE=0", "timezone": "UTC" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    sql(
        &db,
        &format!(
            "update automation_triggers set config = json_set(config, '$.rrule', \
             'FREQ=DAILY;BYHOUR=25') where automation_id = '{unreadable}'"
        ),
    );
    let trigger: String = rusqlite::Connection::open(&db.path)
        .unwrap()
        .query_row(
            "select id from automation_triggers where automation_id = ?1",
            [&unreadable],
            |r| r.get(0),
        )
        .unwrap();
    let conn = rusqlite::Connection::open(&db.path).unwrap();
    assert_eq!(store::report_unreadable(&conn, ms(NOW)).unwrap(), [trigger]);
}

mod scheduling {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;
    use crate::procedures::automations::scheduler::{MISSED_AFTER_MS, Scheduler, Tick};

    struct Clock(Arc<AtomicI64>);

    impl Clock {
        fn set(&self, iso: &str) {
            self.0.store(ms(iso), Ordering::SeqCst);
        }
        fn at(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    /// An hourly automation due at 01:00 UTC, with a clock the test moves.
    fn setup(db: &Db) -> (Clock, Arc<FakeHost>, dispatcher::Env, String) {
        let clock = Clock(Arc::new(AtomicI64::new(ms("2027-01-01T00:30:00.000Z"))));
        let env = env_at(db, clock.at());
        let id = json_of(
            &env,
            "automation.create",
            json!({ "name": "Hourly", "prompt": "p", "agent": "claude",
                    "rrule": "FREQ=HOURLY", "dtstart": "2027-01-01T00:00:00.000Z", "timezone": "UTC" }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let host = Arc::new(FakeHost::default());
        let mut dispatch = dispatch_env(db, Some(host.clone()), false);
        let shared = clock.0.clone();
        dispatch.now = Arc::new(move || shared.load(Ordering::SeqCst));
        (clock, host, dispatch, id)
    }

    /// A tick at the fake clock's time, with `env` for the runs it starts.
    async fn tick_now(scheduler: &Scheduler, env: &dispatcher::Env) -> Tick {
        scheduler
            .tick(&env.db, (env.now)(), || async { env.clone() })
            .await
    }

    fn runs(db: &Db) -> Vec<(String, i64)> {
        let conn = rusqlite::Connection::open(&db.path).unwrap();
        let mut select = conn
            .prepare("select status, scheduled_for from automation_runs order by created_at, id")
            .unwrap();
        select
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn next_run(db: &Db) -> Option<i64> {
        rusqlite::Connection::open(&db.path)
            .unwrap()
            .query_row("select next_run_at from automation_triggers", [], |r| {
                r.get(0)
            })
            .unwrap()
    }

    #[test]
    fn a_due_schedule_runs_once_and_moves_to_its_next_occurrence() {
        let db = host_db();
        let (clock, host, env, _) = setup(&db);
        let scheduler = Scheduler::default();
        assert_eq!(block(tick_now(&scheduler, &env)).dispatched.len(), 0);
        clock.set("2027-01-01T01:00:20.000Z");
        let tick = block(tick_now(&scheduler, &env));
        assert_eq!(tick.dispatched.len(), 1);
        assert!(matches!(tick.dispatched[0], Outcome::Dispatched { .. }));
        assert_eq!(
            runs(&db),
            [("dispatched".into(), ms("2027-01-01T01:00:00.000Z"))]
        );
        assert_eq!(next_run(&db), Some(ms("2027-01-01T02:00:00.000Z")));
        // The next tick in the same minute finds nothing due.
        assert_eq!(block(tick_now(&scheduler, &env)), Tick::default());
        assert_eq!(
            host.procedures()
                .iter()
                .filter(|p| *p == "agents.run")
                .count(),
            1
        );
    }

    #[test]
    fn overlapping_ticks_fire_once() {
        let db = host_db();
        let (clock, host, env, _) = setup(&db);
        clock.set("2027-01-01T01:00:20.000Z");
        let scheduler = Scheduler::default();
        let (a, b) = block(async {
            futures_util::join!(tick_now(&scheduler, &env), tick_now(&scheduler, &env))
        });
        assert_eq!(a.dispatched.len() + b.dispatched.len(), 1);
        assert_eq!(runs(&db).len(), 1);
        assert_eq!(
            host.procedures()
                .iter()
                .filter(|p| *p == "agents.run")
                .count(),
            1
        );
    }

    #[test]
    fn the_run_index_refuses_a_second_run_for_the_same_time() {
        let db = host_db();
        let (clock, _, env, _) = setup(&db);
        clock.set("2027-01-01T01:00:20.000Z");
        let scheduler = Scheduler::default();
        block(tick_now(&scheduler, &env));
        // The schedule is moved back, as a second host on the same database might see it.
        sql(
            &db,
            &format!(
                "update automation_triggers set next_run_at = {}",
                ms("2027-01-01T01:00:00.000Z")
            ),
        );
        let again = block(tick_now(&scheduler, &env));
        assert_eq!(again.dispatched, [Outcome::Conflict]);
        assert_eq!(runs(&db).len(), 1);
    }

    #[test]
    fn a_run_more_than_ten_minutes_late_is_missed_once_and_not_started() {
        let db = host_db();
        let (clock, host, env, _) = setup(&db);
        // Closed from before 01:00 until 04:30: one missed run, not three.
        clock.set("2027-01-01T04:30:00.000Z");
        let scheduler = Scheduler::default();
        let tick = block(tick_now(&scheduler, &env));
        assert_eq!((tick.missed, tick.dispatched.len()), (1, 0));
        assert_eq!(
            runs(&db),
            [("skipped_offline".into(), ms("2027-01-01T01:00:00.000Z"))]
        );
        assert_eq!(next_run(&db), Some(ms("2027-01-01T05:00:00.000Z")));
        assert!(host.procedures().is_empty());
        // Exactly ten minutes late still runs.
        clock.set("2027-01-01T05:00:00.000Z");
        clock.0.fetch_add(MISSED_AFTER_MS, Ordering::SeqCst);
        assert_eq!(block(tick_now(&scheduler, &env)).dispatched.len(), 1);
    }

    #[test]
    fn a_tick_with_nothing_due_reads_no_host_settings() {
        let db = host_db();
        let (clock, _, _, _) = setup(&db);
        let scheduler = Scheduler::default();
        fn unread() -> dispatcher::Env {
            panic!("the dispatcher's settings were read")
        }
        let tick = block(scheduler.tick(&db.path, clock.at(), || async { unread() }));
        assert_eq!(tick, Tick::default());
    }

    #[test]
    fn paused_and_archived_automations_do_not_run() {
        let db = host_db();
        let (clock, _, env, id) = setup(&db);
        clock.set("2027-01-01T01:00:20.000Z");
        sql(
            &db,
            &format!("update automations set enabled = 0 where id = '{id}'"),
        );
        let scheduler = Scheduler::default();
        assert_eq!(block(tick_now(&scheduler, &env)), Tick::default());
        sql(
            &db,
            &format!("update automations set enabled = 1, archived_at = 1 where id = '{id}'"),
        );
        assert_eq!(block(tick_now(&scheduler, &env)), Tick::default());
        assert!(runs(&db).is_empty());
    }

    #[test]
    fn a_hold_delays_due_runs_and_its_time_does_not_count_toward_missed() {
        let db = host_db();
        let (clock, _, env, _) = setup(&db);
        let scheduler = Scheduler::default();
        clock.set("2027-01-01T00:59:00.000Z");
        scheduler.hold(clock.at());
        clock.set("2027-01-01T01:20:00.000Z");
        assert_eq!(block(tick_now(&scheduler, &env)), Tick::default());
        scheduler.release(clock.at());
        let tick = block(tick_now(&scheduler, &env));
        assert_eq!((tick.missed, tick.dispatched.len()), (0, 1));
    }

    #[test]
    fn a_run_already_late_before_the_hold_still_counts_as_missed() {
        let db = host_db();
        let (clock, _, env, _) = setup(&db);
        let scheduler = Scheduler::default();
        clock.set("2027-01-01T01:15:00.000Z");
        scheduler.hold(clock.at());
        clock.set("2027-01-01T01:40:00.000Z");
        scheduler.release(clock.at());
        let tick = block(tick_now(&scheduler, &env));
        assert_eq!((tick.missed, tick.dispatched.len()), (1, 0));
    }

    async fn next_tick(
        ticks: &mut tokio::sync::mpsc::UnboundedReceiver<tokio::time::Instant>,
    ) -> tokio::time::Instant {
        tokio::time::timeout(std::time::Duration::from_secs(300), ticks.recv())
            .await
            .expect("no tick")
            .unwrap()
    }

    /// Each tick reads the clock, which reports the paused runtime's time: the test waits on
    /// ticks, not on sleeps, and an idle paused runtime jumps straight to the next timer.
    /// `setup` blocks on its own runtime, so it runs before the paused one starts.
    #[test]
    fn the_loop_ticks_at_once_on_wake_and_after_the_interval() {
        let db = host_db();
        let (clock, _, env, _) = setup(&db);
        clock.set("2027-01-01T01:00:20.000Z");
        let paused = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        paused.block_on(async move {
            let scheduler = Arc::new(Scheduler::default());
            let (started, mut ticks) = tokio::sync::mpsc::unbounded_channel();
            let (running, path, at) = (scheduler.clone(), db.path.clone(), clock.0.clone());
            let task = tokio::spawn(async move {
                let now = move || {
                    started.send(tokio::time::Instant::now()).unwrap();
                    at.load(Ordering::SeqCst)
                };
                running
                    .run(&path, now, || {
                        let env = env.clone();
                        async move { env }
                    })
                    .await;
            });
            let first = next_tick(&mut ticks).await;
            scheduler.wake();
            let woken = next_tick(&mut ticks).await;
            assert!(woken - first < scheduler::INTERVAL);
            let timed = next_tick(&mut ticks).await;
            assert!(timed - woken >= scheduler::INTERVAL);
            task.abort();
            assert_eq!(runs(&db).len(), 1);
        });
    }

    #[test]
    fn the_desktop_signals_reach_the_scheduler() {
        let db = host_db();
        let ctx = crate::procedures::tests::ctx(&[("HOST_DB_PATH", db.path.to_str().unwrap())]);
        let signal = |path: &str, input: Value| {
            let procedure = crate::procedures::lookup(path, &ctx).unwrap();
            assert!(crate::procedures::is_mutation(path));
            block((procedure.run)(
                ctx.clone(),
                Call {
                    path: path.into(),
                    input: Some(json!({ "json": input })),
                },
                Caller::default(),
            ))
        };
        assert!(matches!(
            signal("automationScheduler.setHeld", json!({ "held": true })),
            Answer::Value(_)
        ));
        assert!(matches!(
            signal("automationScheduler.wake", Value::Null),
            Answer::Value(_)
        ));
        assert!(matches!(
            signal("automationScheduler.setHeld", json!({})),
            Answer::Error(..)
        ));
        assert!(matches!(
            signal("automationScheduler.setHeld", json!({ "held": false })),
            Answer::Value(_)
        ));
    }
}
