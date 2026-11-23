//! What a call changes, for the write waves (wave 2 on): rows in the host database, files under
//! named folders, and messages on `/events`. Every call runs from the same starting state: the
//! harness restores the database and the folders before each call.
//!
//! Ids from `randomUUID` and times from `Date.now()` differ on every run. They are written as
//! `<uuid-N>`, numbered by first appearance across the answer and the changes, so an id the
//! answer returns must be the id the row holds, and as `<now>`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use base64::Engine;
use futures_util::StreamExt;
use regex::Regex;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// `--effects F`: what the harness watches, with `${NAME}` taken from the environment.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    /// The host database both hosts use.
    pub db: PathBuf,
    /// Folders a call may write, by name: `{"claude": "${HOME}/.claude"}`.
    #[serde(default)]
    pub trees: BTreeMap<String, PathBuf>,
    /// How long to wait after the answer for events and late writes.
    #[serde(default = "default_settle_ms")]
    pub settle_ms: u64,
    /// Event types no call causes, such as the port scanner's `port:changed`.
    #[serde(default)]
    pub ignore_events: BTreeSet<String>,
}

fn default_settle_ms() -> u64 {
    300
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let mut value: Value = serde_json::from_str(&text)?;
        crate::record::expand(&mut value)?;
        Ok(serde_json::from_value(value)?)
    }
}

// ── Database ─────────────────────────────────────────────────────────

struct Table {
    columns: Vec<String>,
    /// `INTEGER PRIMARY KEY`: the rowid is a column, so `select *` carries it.
    rowid_alias: bool,
    /// Rows by their primary key (the rowid when there is none), as JSON text.
    rows: BTreeMap<String, Map<String, Value>>,
}

type Dump = BTreeMap<String, Table>;

const ROWID: &str = "<rowid>";

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn cell(value: ValueRef<'_>) -> Value {
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        ValueRef::Text(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => json!(text),
            Err(_) => json!({ "textBytes": b64(bytes) }),
        },
        ValueRef::Blob(bytes) => json!({ "blob": b64(bytes) }),
    }
}

/// Every table in `schema`, `sqlite_sequence` included, other `sqlite_` tables left out.
fn dump(conn: &Connection, schema: &str) -> Result<Dump> {
    let names: Vec<String> = conn
        .prepare(&format!(
            "select name from {schema}.sqlite_master where type = 'table'
               and (name = 'sqlite_sequence' or name not like 'sqlite\\_%' escape '\\')
             order by name"
        ))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Dump::new();
    for name in names {
        let mut info: Vec<(String, String, i64)> = conn
            .prepare("select name, type, pk from pragma_table_info(?1, ?2)")?
            .query_map([&name, schema], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let columns: Vec<String> = info.iter().map(|(c, _, _)| c.clone()).collect();
        info.retain(|(_, _, pk)| *pk > 0);
        info.sort_by_key(|(_, _, pk)| *pk);
        let rowid_alias = info.len() == 1 && info[0].1.eq_ignore_ascii_case("integer");
        let key_columns: Vec<String> = info.into_iter().map(|(c, _, _)| c).collect();
        let mut statement = conn.prepare(&format!(
            "select rowid, * from {schema}.{} order by rowid",
            quote(&name)
        ))?;
        let mut rows = BTreeMap::new();
        let mut cursor = statement.query([])?;
        while let Some(row) = cursor.next()? {
            let mut map = Map::new();
            if !rowid_alias {
                map.insert(ROWID.into(), cell(row.get_ref(0)?));
            }
            for (i, column) in columns.iter().enumerate() {
                map.insert(column.clone(), cell(row.get_ref(i + 1)?));
            }
            let key = if key_columns.is_empty() {
                map.get(ROWID).cloned().unwrap_or(Value::Null).to_string()
            } else {
                Value::Array(key_columns.iter().map(|c| map[c].clone()).collect()).to_string()
            };
            rows.insert(key, map);
        }
        out.insert(
            name,
            Table {
                columns,
                rowid_alias,
                rows,
            },
        );
    }
    Ok(out)
}

/// The rows each table gained, lost and changed. A changed row lists only the columns that
/// changed; `<rowid>` among them means the row was deleted and inserted again.
fn diff_db(before: &Dump, after: &Dump) -> Map<String, Value> {
    let mut out = Map::new();
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for name in names {
        let (old, new) = match (before.get(name), after.get(name)) {
            (Some(old), Some(new)) => (old, new),
            (None, _) => {
                out.insert(name.clone(), json!({ "table": "created" }));
                continue;
            }
            (_, None) => {
                out.insert(name.clone(), json!({ "table": "dropped" }));
                continue;
            }
        };
        let mut added = Vec::new();
        let mut changed = Vec::new();
        for (key, row) in &new.rows {
            match old.rows.get(key) {
                None => added.push(Value::Object(row.clone())),
                Some(was) if was != row => {
                    let columns: BTreeSet<&String> = was.keys().chain(row.keys()).collect();
                    let differ: Vec<&String> = columns
                        .into_iter()
                        .filter(|c| was.get(*c) != row.get(*c))
                        .collect();
                    let pick = |map: &Map<String, Value>| -> Map<String, Value> {
                        differ
                            .iter()
                            .filter_map(|c| map.get(*c).map(|v| ((*c).clone(), v.clone())))
                            .collect()
                    };
                    changed.push(json!({
                        "key": serde_json::from_str::<Value>(key).unwrap_or(Value::Null),
                        "before": pick(was),
                        "after": pick(row),
                    }));
                }
                Some(_) => {}
            }
        }
        let removed: Vec<Value> = old
            .rows
            .iter()
            .filter(|(key, _)| !new.rows.contains_key(*key))
            .map(|(_, row)| Value::Object(row.clone()))
            .collect();
        let mut table = Map::new();
        for (label, list) in [("added", added), ("removed", removed), ("changed", changed)] {
            if !list.is_empty() {
                table.insert(label.into(), Value::Array(list));
            }
        }
        if !table.is_empty() {
            out.insert(name.clone(), Value::Object(table));
        }
    }
    out
}

/// Puts the named tables back as `baseline` holds them, rowids included, in one transaction.
fn restore_tables(conn: &mut Connection, names: &[String], layout: &Dump) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for name in names {
        let table = layout
            .get(name)
            .with_context(|| format!("table {name} was created by a call; restore by hand"))?;
        let quoted = quote(name);
        tx.execute(&format!("delete from main.{quoted}"), [])?;
        let columns = table
            .columns
            .iter()
            .map(|c| quote(c))
            .collect::<Vec<_>>()
            .join(", ");
        let (into, select) = if table.rowid_alias {
            (columns.clone(), columns)
        } else {
            (format!("rowid, {columns}"), format!("rowid, {columns}"))
        };
        tx.execute(
            &format!("insert into main.{quoted} ({into}) select {select} from baseline.{quoted}"),
            [],
        )?;
    }
    tx.commit()?;
    Ok(())
}

// ── Files ────────────────────────────────────────────────────────────

/// Files above this size are compared by their SHA-256.
const INLINE_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, PartialEq)]
struct Entry {
    json: Value,
    /// Files only: a write that leaves the bytes as they were still moves it.
    modified: Option<SystemTime>,
}

fn entry(path: &Path) -> Result<Entry> {
    let meta = std::fs::symlink_metadata(path)?;
    let mode = format!("{:o}", meta.permissions().mode() & 0o7777);
    let kind = meta.file_type();
    if kind.is_symlink() {
        let target = std::fs::read_link(path)?;
        return Ok(Entry {
            json: json!({ "kind": "symlink", "target": target.to_string_lossy() }),
            modified: None,
        });
    }
    if kind.is_dir() {
        return Ok(Entry {
            json: json!({ "kind": "dir", "mode": mode }),
            modified: None,
        });
    }
    if !kind.is_file() {
        return Ok(Entry {
            json: json!({ "kind": "other" }),
            modified: None,
        });
    }
    let mut json = json!({ "kind": "file", "mode": mode, "size": meta.len() });
    let bytes = std::fs::read(path)?;
    let content = if meta.len() > INLINE_LIMIT {
        use sha2::Digest;
        let hash = sha2::Sha256::digest(&bytes);
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        ("sha256", json!(hex))
    } else {
        match String::from_utf8(bytes) {
            Ok(text) => ("text", json!(text)),
            Err(e) => (
                "base64",
                json!(base64::engine::general_purpose::STANDARD.encode(e.as_bytes())),
            ),
        }
    };
    json[content.0] = content.1;
    Ok(Entry {
        json,
        modified: meta.modified().ok(),
    })
}

/// Every entry under `root` by its path relative to it, `.` for the root itself. A missing
/// root has no entries.
fn scan(root: &Path) -> Result<BTreeMap<String, Entry>> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeMap<String, Entry>) -> Result<()> {
        for child in std::fs::read_dir(dir)? {
            let child = child?;
            let name = child.file_name().to_string_lossy().into_owned();
            let rel = if rel == "." {
                name
            } else {
                format!("{rel}/{name}")
            };
            let path = child.path();
            let found = entry(&path)?;
            let is_dir = found.json["kind"] == "dir";
            out.insert(rel.clone(), found);
            if is_dir {
                walk(&path, &rel, out)?;
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    if std::fs::symlink_metadata(root).is_err() {
        return Ok(out);
    }
    let top = entry(root)?;
    let is_dir = top.json["kind"] == "dir";
    out.insert(".".into(), top);
    if is_dir {
        walk(root, ".", &mut out)?;
    }
    Ok(out)
}

fn diff_tree(
    label: &str,
    before: &BTreeMap<String, Entry>,
    after: &BTreeMap<String, Entry>,
    out: &mut [Vec<Value>; 3],
) {
    let path = |rel: &str| {
        if rel == "." {
            label.to_owned()
        } else {
            format!("{label}/{rel}")
        }
    };
    let with_path = |rel: &str, e: &Entry| {
        let mut v = json!({ "path": path(rel) });
        if let (Value::Object(target), Value::Object(fields)) = (&mut v, &e.json) {
            target.extend(fields.clone());
        }
        v
    };
    for (rel, new) in after {
        match before.get(rel) {
            None => out[0].push(with_path(rel, new)),
            Some(old) if old.json != new.json => out[2].push(json!({
                "path": path(rel), "before": old.json, "after": new.json,
            })),
            Some(old) if old.modified != new.modified => {
                out[2].push(json!({ "path": path(rel), "touched": true }));
            }
            Some(_) => {}
        }
    }
    for (rel, old) in before {
        if !after.contains_key(rel) {
            out[1].push(with_path(rel, old));
        }
    }
}

/// Copies `from` to `to` with modes and modification times, symlinks as symlinks.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(from)?, to)?;
        return Ok(());
    }
    if kind.is_dir() {
        std::fs::create_dir(to)?;
        for child in std::fs::read_dir(from)? {
            let child = child?;
            copy_tree(&child.path(), &to.join(child.file_name()))?;
        }
    } else {
        std::fs::copy(from, to)?;
    }
    // Last, so a read-only folder still takes its children first.
    std::fs::set_permissions(to, meta.permissions())?;
    let times = std::fs::FileTimes::new()
        .set_accessed(meta.accessed()?)
        .set_modified(meta.modified()?);
    std::fs::File::open(to)?.set_times(times)?;
    Ok(())
}

fn remove_any(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(meta) if meta.is_dir() => {
            // A folder a call made read-only must still go.
            make_writable(path)?;
            Ok(std::fs::remove_dir_all(path)?)
        }
        Ok(_) => Ok(std::fs::remove_file(path)?),
    }
}

fn make_writable(dir: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Ok(());
    }
    let mut perms = meta.permissions();
    perms.set_mode(perms.mode() | 0o700);
    std::fs::set_permissions(dir, perms)?;
    for child in std::fs::read_dir(dir)? {
        make_writable(&child?.path())?;
    }
    Ok(())
}

// ── Ids and times ────────────────────────────────────────────────────

static UUID: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").ok()
});
static NUMBER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)?").ok());

fn uuids_in(value: &Value, out: &mut HashSet<String>) {
    match value {
        Value::String(text) => strings_uuids(text, out),
        Value::Array(items) => items.iter().for_each(|v| uuids_in(v, out)),
        Value::Object(map) => map.iter().for_each(|(k, v)| {
            strings_uuids(k, out);
            uuids_in(v, out);
        }),
        _ => {}
    }
}

fn strings_uuids(text: &str, out: &mut HashSet<String>) {
    if let Some(re) = UUID.as_ref() {
        out.extend(re.find_iter(text).map(|m| m.as_str().to_owned()));
    }
}

/// Rewrites fresh ids and current times. `numbers` is `None` while sorting (every fresh id
/// reads `<uuid>`), and numbers them by first appearance otherwise.
struct Fresh<'a> {
    known: &'a HashSet<String>,
    from_ms: f64,
    to_ms: f64,
    numbers: Option<BTreeMap<String, usize>>,
}

impl Fresh<'_> {
    fn now(&self, n: f64) -> bool {
        n >= self.from_ms && n <= self.to_ms
    }

    fn text(&mut self, text: &str) -> String {
        let known = self.known;
        let numbers = &mut self.numbers;
        let text = match UUID.as_ref() {
            Some(re) => re
                .replace_all(text, |c: &regex::Captures<'_>| {
                    let id = &c[0];
                    if known.contains(id) {
                        return id.to_owned();
                    }
                    match numbers {
                        None => "<uuid>".to_owned(),
                        Some(map) => {
                            let next = map.len() + 1;
                            format!("<uuid-{}>", map.entry(id.to_owned()).or_insert(next))
                        }
                    }
                })
                .into_owned(),
            None => text.to_owned(),
        };
        // `Date.now()` inside a string: 13 digits before any fraction.
        match NUMBER.as_ref() {
            Some(re) => re
                .replace_all(&text, |c: &regex::Captures<'_>| {
                    let digits = &c[0];
                    let whole = digits.split('.').next().unwrap_or_default();
                    let is_now = whole.len() == 13 && digits.parse().is_ok_and(|n| self.now(n));
                    if is_now {
                        "<now>".to_owned()
                    } else {
                        digits.to_owned()
                    }
                })
                .into_owned(),
            None => text,
        }
    }

    fn value(&mut self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Number(n) if n.as_f64().is_some_and(|f| self.now(f)) => {
                *value = json!("<now>");
            }
            Value::Array(items) => items.iter_mut().for_each(|v| self.value(v)),
            Value::Object(map) => {
                let old = std::mem::take(map);
                for (key, mut item) in old {
                    let key = self.text(&key);
                    self.value(&mut item);
                    map.insert(key, item);
                }
            }
            _ => {}
        }
    }
}

/// Lists in the changes have no order of their own: rows by key, files by path. They are
/// sorted by their content with fresh ids and times masked, which reads the same every run.
fn sort_lists(changes: &mut Value, fresh: &mut Fresh<'_>) {
    let mut sort = |list: &mut Value| {
        if let Value::Array(items) = list {
            items.sort_by_cached_key(|item| {
                let mut masked = item.clone();
                fresh.value(&mut masked);
                masked.to_string()
            });
        }
    };
    if let Some(Value::Object(tables)) = changes.get_mut("db") {
        for table in tables.values_mut() {
            if let Value::Object(lists) = table {
                lists.values_mut().for_each(&mut sort);
            }
        }
    }
    if let Some(Value::Object(lists)) = changes.get_mut("files") {
        lists.values_mut().for_each(&mut sort);
    }
}

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

// ── Events ───────────────────────────────────────────────────────────

/// A client of `/events` that keeps every message it receives.
pub struct EventTap {
    received: Arc<Mutex<Vec<Value>>>,
    closed: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

impl EventTap {
    pub async fn connect(base: &str, secret: &str) -> Result<Self> {
        use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
        let url = format!(
            "{}/events",
            base.trim_end_matches('/').replacen("http", "ws", 1)
        );
        let mut request = url.into_client_request()?;
        request
            .headers_mut()
            .insert("authorization", format!("Bearer {secret}").parse()?);
        let (mut stream, _) = tokio_tungstenite::connect_async(request)
            .await
            .context("connect to /events")?;
        let received: Arc<Mutex<Vec<Value>>> = Arc::default();
        let closed: Arc<AtomicBool> = Arc::default();
        let (sink, done) = (Arc::clone(&received), Arc::clone(&closed));
        let task = tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                if let Message::Text(text) = message {
                    let value = serde_json::from_str(&text).unwrap_or_else(|_| json!(&*text));
                    sink.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(value);
                }
            }
            done.store(true, Ordering::SeqCst);
        });
        Ok(Self {
            received,
            closed,
            task,
        })
    }

    /// The messages received since the last call. An error once the socket closed: events
    /// after that would be missed without a trace.
    pub fn take(&self) -> Result<Vec<Value>> {
        let taken =
            std::mem::take(&mut *self.received.lock().unwrap_or_else(PoisonError::into_inner));
        if self.closed.load(Ordering::SeqCst) {
            bail!("/events closed");
        }
        Ok(taken)
    }
}

impl Drop for EventTap {
    fn drop(&mut self) {
        self.task.abort();
    }
}

// ── The harness ──────────────────────────────────────────────────────

struct Tree {
    label: String,
    root: PathBuf,
    /// The starting copy; `None` when the folder did not exist.
    pristine: Option<PathBuf>,
    baseline: BTreeMap<String, Entry>,
}

/// The harness deletes and rewrites what it watches, so it only takes a scratch copy: the
/// database must not be Organon's own, and each folder must sit in the scratch folder that
/// holds the database's folder (`<scratch>/data/host.db`), never at or above the database.
fn guard(config: &Config) -> Result<()> {
    let db = config
        .db
        .canonicalize()
        .with_context(|| format!("no database at {}", config.db.display()))?;
    if let Some(home) = std::env::var_os("HOME")
        && db.starts_with(PathBuf::from(home).join(".organon"))
    {
        bail!("{} is Organon's own database: use a copy", db.display());
    }
    let data = db.parent().context("the database has no folder")?;
    let scratch = data
        .parent()
        .context("the database's folder has no folder")?;
    for (label, root) in &config.trees {
        let plain = root.is_absolute()
            && root
                .components()
                .all(|c| !matches!(c, std::path::Component::ParentDir));
        // The folder may not exist yet: the nearest one that does is resolved, the rest kept.
        let real = root.ancestors().find(|p| p.exists()).and_then(|existing| {
            let rest = root.strip_prefix(existing).ok()?;
            Some(existing.canonicalize().ok()?.join(rest))
        });
        let inside = real
            .as_deref()
            .is_some_and(|r| r.starts_with(scratch) && r != scratch && !data.starts_with(r));
        if !plain || !inside {
            bail!(
                "folder {label} ({}) is not inside {} next to the database",
                root.display(),
                scratch.display()
            );
        }
    }
    Ok(())
}

/// Snapshots the database and the folders, and puts them back.
pub struct Harness {
    conn: Connection,
    work: PathBuf,
    baseline: Dump,
    trees: Vec<Tree>,
    known: HashSet<String>,
    pub settle: Duration,
    ignore_events: BTreeSet<String>,
}

impl Harness {
    /// Takes the starting state: a copy of the database next to it, and of every folder.
    pub fn start(config: Config) -> Result<Self> {
        guard(&config)?;
        let work = config
            .db
            .parent()
            .context("the database has no folder")?
            .join(format!("effects-baseline-{}", std::process::id()));
        remove_any(&work)?;
        std::fs::create_dir_all(work.join("trees"))?;
        let copy = work.join("host.db");
        let conn = Connection::open_with_flags(
            &config.db,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("open {}", config.db.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute("vacuum into ?1", [copy.to_string_lossy()])?;
        conn.execute("attach database ?1 as baseline", [copy.to_string_lossy()])?;
        let baseline = dump(&conn, "baseline")?;
        let mut known = HashSet::new();
        for table in baseline.values() {
            for row in table.rows.values() {
                row.values().for_each(|v| uuids_in(v, &mut known));
            }
        }
        let mut trees = Vec::new();
        for (label, root) in config.trees {
            let baseline = scan(&root)?;
            for (rel, e) in &baseline {
                strings_uuids(rel, &mut known);
                uuids_in(&e.json, &mut known);
            }
            let pristine = if baseline.is_empty() {
                None
            } else {
                let to = work.join("trees").join(&label);
                copy_tree(&root, &to)?;
                Some(to)
            };
            trees.push(Tree {
                label,
                root,
                pristine,
                baseline,
            });
        }
        Ok(Self {
            conn,
            work,
            baseline,
            trees,
            known,
            settle: Duration::from_millis(config.settle_ms),
            ignore_events: config.ignore_events,
        })
    }

    /// What changed since the start: `{"db": …, "files": …}`.
    pub fn capture(&self) -> Result<Value> {
        let now = dump(&self.conn, "main")?;
        let mut lists: [Vec<Value>; 3] = Default::default();
        for tree in &self.trees {
            diff_tree(&tree.label, &tree.baseline, &scan(&tree.root)?, &mut lists);
        }
        let mut files = Map::new();
        for (label, list) in ["added", "removed", "changed"].into_iter().zip(lists) {
            if !list.is_empty() {
                files.insert(label.into(), Value::Array(list));
            }
        }
        Ok(json!({ "db": diff_db(&self.baseline, &now), "files": files }))
    }

    /// Back to the starting state: the tables that differ, and every folder.
    pub fn restore(&mut self) -> Result<()> {
        let now = dump(&self.conn, "main")?;
        let changed: Vec<String> = diff_db(&self.baseline, &now).keys().cloned().collect();
        if !changed.is_empty() {
            restore_tables(&mut self.conn, &changed, &self.baseline)?;
        }
        for tree in &self.trees {
            remove_any(&tree.root)?;
            if let Some(pristine) = &tree.pristine {
                copy_tree(pristine, &tree.root)?;
            }
        }
        Ok(())
    }

    /// Rewrites fresh ids and current times in the answer and the changes, and puts the
    /// changes' lists in a stable order. `input` is the call's: ids it names are not fresh.
    pub fn normalize(
        &self,
        outcome: &mut Value,
        changes: &mut Value,
        input: Option<&Value>,
        from_ms: f64,
        to_ms: f64,
    ) {
        let mut known = self.known.clone();
        if let Some(input) = input {
            uuids_in(input, &mut known);
        }
        let mut fresh = Fresh {
            known: &known,
            from_ms: from_ms.floor(),
            to_ms: to_ms.ceil(),
            numbers: None,
        };
        sort_lists(changes, &mut fresh);
        fresh.numbers = Some(BTreeMap::new());
        fresh.value(outcome);
        fresh.value(changes);
    }

    /// The events a call may have caused: every type but the ignored ones.
    pub fn events(&self, received: Vec<Value>) -> Value {
        Value::Array(
            received
                .into_iter()
                .filter(|e| {
                    !e["type"]
                        .as_str()
                        .is_some_and(|t| self.ignore_events.contains(t))
                })
                .collect(),
        )
    }

    /// Restores the starting state and removes the copies.
    pub fn finish(mut self) -> Result<()> {
        self.restore()?;
        self.conn.execute("detach database baseline", [])?;
        remove_any(&self.work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Result<(tempfile::TempDir, Config)> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir(dir.path().join("data"))?;
        let db = dir.path().join("data/host.db");
        Connection::open(&db)?.execute_batch(
            "pragma journal_mode = wal;
             create table settings (id integer primary key, mode text, updated_at integer);
             create table tags (scope text not null, tag text not null, color text,
                 primary key (scope, tag));
             create table things (id text primary key, label text, created_at integer);
             insert into settings values (1, 'none', 1);
             insert into tags values ('s', 'b', null), ('s', 'a', 'red');
             insert into things values ('0b0e3f4c-1111-4222-8333-944455556666', 'old', 1);",
        )?;
        let tree = dir.path().join("tree");
        std::fs::create_dir_all(tree.join("sub"))?;
        std::fs::write(tree.join("a.txt"), "one")?;
        std::fs::write(tree.join("sub/bin"), [0xff, 0xfe])?;
        std::os::unix::fs::symlink("a.txt", tree.join("link"))?;
        let config = Config {
            db,
            trees: BTreeMap::from([("fix".to_owned(), tree)]),
            settle_ms: 0,
            ignore_events: BTreeSet::from(["port:changed".to_owned()]),
        };
        Ok((dir, config))
    }

    fn rows(db: &Path, sql: &str) -> Result<Vec<String>> {
        let conn = Connection::open(db)?;
        let mut statement = conn.prepare(sql)?;
        let out = statement
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(out)
    }

    #[test]
    fn captures_rows_and_files_a_call_changed_then_restores_them() -> Result<()> {
        let (dir, config) = setup()?;
        let db = config.db.clone();
        let tree = dir.path().join("tree");
        let mut harness = Harness::start(config)?;
        assert_eq!(harness.capture()?, json!({ "db": {}, "files": {} }));

        let order_before = rows(&db, "select tag from tags order by rowid")?;
        {
            let other = Connection::open(&db)?;
            other.execute_batch(
                "update settings set mode = 'custom', updated_at = 2 where id = 1;
                 delete from tags where tag = 'b'; insert into tags values ('s', 'b', null);
                 insert into things values ('fresh', 'new', 3);",
            )?;
        }
        std::fs::write(tree.join("a.txt"), "two")?;
        std::fs::write(tree.join("new.txt"), "x")?;
        std::fs::remove_file(tree.join("sub/bin"))?;

        let changes = harness.capture()?;
        assert_eq!(
            changes["db"]["settings"]["changed"],
            json!([{ "key": [1], "before": { "mode": "none", "updated_at": 1 },
                     "after": { "mode": "custom", "updated_at": 2 } }])
        );
        // Deleted and inserted again: the same columns, a new rowid.
        assert_eq!(
            changes["db"]["tags"]["changed"][0]["before"],
            json!({ "<rowid>": 1 })
        );
        assert_eq!(changes["db"]["things"]["added"][0]["id"], json!("fresh"));
        assert_eq!(changes["files"]["added"][0]["path"], "fix/new.txt");
        assert_eq!(changes["files"]["removed"][0]["path"], "fix/sub/bin");
        assert_eq!(changes["files"]["removed"][0]["base64"], "//4=");
        assert_eq!(changes["files"]["changed"][0]["after"]["text"], "two");

        harness.restore()?;
        assert_eq!(harness.capture()?, json!({ "db": {}, "files": {} }));
        assert_eq!(
            rows(&db, "select tag from tags order by rowid")?,
            order_before
        );
        assert_eq!(
            std::fs::read_link(tree.join("link"))?,
            PathBuf::from("a.txt")
        );
        harness.finish()?;
        assert!(
            !dir.path()
                .join(format!("data/effects-baseline-{}", std::process::id()))
                .exists()
        );
        Ok(())
    }

    #[test]
    fn only_folders_next_to_a_scratch_database_are_taken() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("scratch/data");
        std::fs::create_dir_all(&data)?;
        Connection::open(data.join("host.db"))?.execute_batch("create table t (id integer)")?;
        let scratch = dir.path().join("scratch");
        let config = |root: PathBuf| Config {
            db: data.join("host.db"),
            trees: BTreeMap::from([("t".to_owned(), root)]),
            settle_ms: 0,
            ignore_events: BTreeSet::new(),
        };
        assert!(guard(&config(scratch.join("home/.claude"))).is_ok());
        for outside in [
            dir.path().join("elsewhere"),
            scratch.clone(),
            data.clone(),
            scratch.join("home/../../elsewhere"),
            PathBuf::from("relative"),
        ] {
            assert!(guard(&config(outside.clone())).is_err(), "{outside:?}");
        }
        Ok(())
    }

    #[test]
    fn ignored_event_types_are_left_out() -> Result<()> {
        let (_dir, config) = setup()?;
        let harness = Harness::start(config)?;
        let received = vec![
            json!({ "type": "port:changed", "port": 1 }),
            json!({ "type": "tag-folders:changed", "scope": "s" }),
            json!("not an object"),
        ];
        assert_eq!(
            harness.events(received),
            json!([{ "type": "tag-folders:changed", "scope": "s" }, "not an object"])
        );
        harness.finish()
    }

    #[test]
    fn a_file_written_with_the_same_bytes_is_touched() -> Result<()> {
        let (dir, config) = setup()?;
        let file = dir.path().join("tree/a.txt");
        let harness = Harness::start(config)?;
        let old = std::fs::metadata(&file)?.modified()?;
        std::fs::File::options()
            .write(true)
            .open(&file)?
            .set_modified(old + Duration::from_secs(5))?;
        assert_eq!(
            harness.capture()?["files"],
            json!({ "changed": [{ "path": "fix/a.txt", "touched": true }] })
        );
        harness.finish()
    }

    #[test]
    fn restoring_keeps_modification_times() -> Result<()> {
        let (dir, config) = setup()?;
        let file = dir.path().join("tree/a.txt");
        let old = std::fs::metadata(&file)?.modified()?;
        let mut harness = Harness::start(config)?;
        std::fs::write(&file, "changed")?;
        harness.restore()?;
        assert_eq!(std::fs::metadata(&file)?.modified()?, old);
        assert_eq!(std::fs::read_to_string(&file)?, "one");
        harness.finish()
    }

    #[test]
    fn fresh_ids_are_numbered_across_the_answer_and_the_rows() {
        let known = HashSet::from(["0b0e3f4c-1111-4222-8333-944455556666".to_owned()]);
        let id = "7d1f8a2e-5b3c-4d6e-8f90-a1b2c3d4e5f6";
        let other = "11111111-2222-4333-8444-555555555555";
        let mut outcome = json!({ "id": id, "parent": known.iter().next() });
        let mut changes = json!({
            "db": { "things": { "added": [
                { "id": other, "label": "b", "created_at": 1_789_000_000_500_i64 },
                { "id": id, "label": "a", "created_at": 1_789_000_000_400_i64 },
            ] } },
            "files": { "added": [{ "path": format!("fix/{id}.png") }] },
            "events": [],
        });
        let mut fresh = Fresh {
            known: &known,
            from_ms: 1_789_000_000_000.0,
            to_ms: 1_789_000_001_000.0,
            numbers: None,
        };
        sort_lists(&mut changes, &mut fresh);
        fresh.numbers = Some(BTreeMap::new());
        fresh.value(&mut outcome);
        fresh.value(&mut changes);
        assert_eq!(outcome["id"], "<uuid-1>");
        assert_eq!(outcome["parent"], "0b0e3f4c-1111-4222-8333-944455556666");
        let added = &changes["db"]["things"]["added"];
        assert_eq!(added[0]["id"], "<uuid-1>");
        assert_eq!(added[1]["id"], "<uuid-2>");
        assert_eq!(added[0]["created_at"], "<now>");
        assert_eq!(changes["files"]["added"][0]["path"], "fix/<uuid-1>.png");
    }

    #[test]
    fn times_outside_the_call_stay() {
        let known = HashSet::new();
        let mut fresh = Fresh {
            known: &known,
            from_ms: 1_789_000_000_000.0,
            to_ms: 1_789_000_001_000.0,
            numbers: Some(BTreeMap::new()),
        };
        let mut value = json!({
            "at": 1_788_000_000_000_i64,
            "now": 1_789_000_000_001_i64,
            "revision": "1789000000999.25:12",
            "old": "1788000000000:12",
            "order": 3,
        });
        fresh.value(&mut value);
        assert_eq!(
            value,
            json!({
                "at": 1_788_000_000_000_i64,
                "now": "<now>",
                "revision": "<now>:12",
                "old": "1788000000000:12",
                "order": 3,
            })
        );
    }
}
