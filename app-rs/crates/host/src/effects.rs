//! What a call changes, for the write waves (wave 2 on): rows in the host database, files under
//! named folders, and messages on `/events`. Every call runs from the same starting state: the
//! harness restores the database and the folders before each call.
//!
//! Ids from `randomUUID` and times from `Date.now()` differ on every run. They are written as
//! `<uuid-N>`, numbered by first appearance across the answer and the changes (objects in key
//! order), so an id the answer returns must be the id the row holds; and as `<now:int>`,
//! `<now:real>` or `<now:text>` by how the time is stored, `<now>` inside longer text.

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
    /// Tables the original writes on its own, such as `workspaces` when it syncs the refs of a
    /// real worktree the copied database names. They are still restored, but their changes are
    /// not compared. A wave whose procedures write one of them must not list it.
    #[serde(default)]
    pub ignore_tables: BTreeSet<String>,
    /// Tables the original also writes on its own, compared only for the rows whose key holds
    /// the text, such as a fixture's id prefix: `{"workspaces": "5a100000-"}`. A call's change to
    /// any other row of the table is not seen. The text must be in some row's key at the start.
    #[serde(default)]
    pub only_rows: BTreeMap<String, String>,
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
        // JSON has no Infinity or NaN: kept as text, so they never read as NULL.
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map_or_else(|| json!({ "real": f.to_string() }), Value::Number),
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

/// What a `.git` folder holds that is not compared by its bytes, read by git instead: the
/// index (it holds file times and inode numbers, which a restore changes), the objects (named
/// by their content, which the index entries and refs name) and the reflogs (they hold times).
const GIT_READ_NOT_BYTES: [&str; 3] = ["index", "objects", "logs"];

/// A `.git` folder as git reads it: HEAD, the refs, the index entries and the local config.
/// The rest of the folder is compared by its bytes (`scan`). `None` for a folder git does not
/// take as a repository, which is compared by its bytes as any folder; once git takes it, a
/// read that fails is an error, so a broken repository is never two equal empty answers.
fn repository(git_dir: &Path) -> Result<Option<Entry>> {
    let is_repository = std::process::Command::new("git")
        .arg("--git-dir")
        .arg(git_dir)
        .args(["rev-parse", "--git-dir"])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !is_repository {
        return Ok(None);
    }
    // `symbolic-ref -q` and `rev-parse -q --verify` exit 1 for a detached or unborn HEAD.
    let read = |args: &[&str]| -> Result<String> {
        let out = std::process::Command::new("git")
            .arg("--git-dir")
            .arg(git_dir)
            .args(args)
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(std::process::Stdio::null())
            .output()
            .with_context(|| format!("git {args:?} in {}", git_dir.display()))?;
        let quiet_miss = out.status.code() == Some(1) && args.contains(&"-q");
        if !out.status.success() && !quiet_miss {
            bail!(
                "git {args:?} in {}: {}",
                git_dir.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    Ok(Some(Entry {
        json: json!({
            "kind": "repository",
            "head": read(&["symbolic-ref", "-q", "HEAD"])?,
            "commit": read(&["rev-parse", "-q", "--verify", "HEAD"])?,
            "refs": read(&["for-each-ref", "--format=%(refname) %(objectname)"])?,
            "index": read(&["ls-files", "-s"])?,
            "config": read(&["config", "--local", "--list"])?,
        }),
        modified: None,
    }))
}

/// Every entry under `root` by its path relative to it, `.` for the root itself. A missing
/// root has no entries. A `.git` folder is an entry read by `repository`, and its files but
/// `GIT_READ_NOT_BYTES` are entries as any other.
fn scan(root: &Path) -> Result<BTreeMap<String, Entry>> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeMap<String, Entry>, git_top: bool) -> Result<()> {
        for child in std::fs::read_dir(dir)? {
            let child = child?;
            let name = child.file_name().to_string_lossy().into_owned();
            if git_top && GIT_READ_NOT_BYTES.contains(&name.as_str()) {
                continue;
            }
            let rel = if rel == "." {
                name
            } else {
                format!("{rel}/{name}")
            };
            let path = child.path();
            if child.file_name() == ".git"
                && child.file_type()?.is_dir()
                && let Some(repository) = repository(&path)?
            {
                out.insert(rel.clone(), repository);
                walk(&path, &rel, out, true)?;
                continue;
            }
            let found = entry(&path)?;
            let is_dir = found.json["kind"] == "dir";
            out.insert(rel.clone(), found);
            if is_dir {
                walk(&path, &rel, out, false)?;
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
        walk(root, ".", &mut out, false)?;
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

/// Copies `from` to `to` with modes and modification times, symlinks as symlinks. Anything
/// else (a FIFO, a socket) is an error: copying it would block or fail halfway.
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
    } else if kind.is_file() {
        std::fs::copy(from, to)?;
    } else {
        bail!("{} is not a file, folder or symlink", from.display());
    }
    // Times first: a folder without read permission cannot be opened once its mode is set.
    // The mode last, so a read-only folder still takes its children first.
    let times = std::fs::FileTimes::new()
        .set_accessed(meta.accessed()?)
        .set_modified(meta.modified()?);
    std::fs::File::open(to)?.set_times(times)?;
    std::fs::set_permissions(to, meta.permissions())?;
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

/// Every id written in `values`.
pub fn uuids_of(values: &[&Value]) -> HashSet<String> {
    let mut out = HashSet::new();
    values.iter().for_each(|v| uuids_in(v, &mut out));
    out
}

/// Rewrites fresh ids and current times. While `assign` is off, an id with no number yet reads
/// `<uuid>`: lists are sorted that way, before their own ids are numbered.
struct Fresh<'a> {
    known: &'a HashSet<String>,
    from_ms: f64,
    to_ms: f64,
    numbers: BTreeMap<String, usize>,
    assign: bool,
    /// Keys two different keys became: one of the two entries would be lost.
    collisions: Vec<String>,
}

impl Fresh<'_> {
    fn now(&self, n: f64) -> bool {
        n >= self.from_ms && n <= self.to_ms
    }

    /// `Date.now()` written as text: 13 digits before any fraction, inside the call.
    fn now_text(&self, digits: &str) -> bool {
        let whole = digits.split('.').next().unwrap_or_default();
        whole.len() == 13 && digits.parse().is_ok_and(|n| self.now(n))
    }

    fn id(&mut self, id: &str) -> String {
        if self.known.contains(id) {
            return id.to_owned();
        }
        if let Some(n) = self.numbers.get(id) {
            return format!("<uuid-{n}>");
        }
        if !self.assign {
            return "<uuid>".to_owned();
        }
        let n = self.numbers.len() + 1;
        self.numbers.insert(id.to_owned(), n);
        format!("<uuid-{n}>")
    }

    fn text(&mut self, text: &str) -> String {
        let whole = NUMBER
            .as_ref()
            .and_then(|re| re.find(text))
            .is_some_and(|m| m.len() == text.len());
        if whole && self.now_text(text) {
            // A time stored as text keeps its kind apart from a number.
            return "<now:text>".to_owned();
        }
        let text = match UUID.as_ref() {
            Some(re) => re
                .replace_all(text, |c: &regex::Captures<'_>| self.id(&c[0]))
                .into_owned(),
            None => text.to_owned(),
        };
        match NUMBER.as_ref() {
            Some(re) => re
                .replace_all(&text, |c: &regex::Captures<'_>| {
                    if self.now_text(&c[0]) {
                        "<now>".to_owned()
                    } else {
                        c[0].to_owned()
                    }
                })
                .into_owned(),
            None => text,
        }
    }

    fn value(&mut self, value: &mut Value) {
        if let Value::Number(n) = value
            && n.as_f64().is_some_and(|f| self.now(f))
        {
            // INTEGER and REAL stay apart: a port storing the other kind must not match.
            let kind = if n.is_f64() {
                "<now:real>"
            } else {
                "<now:int>"
            };
            *value = json!(kind);
            return;
        }
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Array(items) => items.iter_mut().for_each(|v| self.value(v)),
            Value::Object(map) => {
                let mut entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
                // Numbered in key order, whatever order the host wrote the keys in.
                let mut order: Vec<usize> = (0..entries.len()).collect();
                order.sort_by(|a, b| entries[*a].0.cmp(&entries[*b].0));
                for i in order {
                    let (key, item) = &mut entries[i];
                    *key = self.text(key);
                    self.value(item);
                }
                for (key, item) in entries {
                    if map.contains_key(&key) {
                        self.collisions.push(key.clone());
                    }
                    map.insert(key, item);
                }
            }
            _ => {}
        }
    }
}

/// Sorts one list of changes (rows by key and files by path have no order of their own) by
/// its content as `fresh` reads it. Two items that still read the same would take their
/// order from random ids: that is an error, not noise.
fn sort_list(list: &mut Value, fresh: &mut Fresh<'_>) -> Result<()> {
    let Value::Array(items) = list else {
        return Ok(());
    };
    let mut keyed: Vec<(String, Value)> = items
        .drain(..)
        .map(|item| {
            let mut masked = item.clone();
            fresh.value(&mut masked);
            (masked.to_string(), item)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(pair) = keyed
        .windows(2)
        .find(|w| w[0].0 == w[1].0 && w[0].1 != w[1].1)
    {
        bail!(
            "two changes read the same once fresh ids are masked, so their order is random: {}",
            pair[0].0
        );
    }
    items.extend(keyed.into_iter().map(|(_, item)| item));
    Ok(())
}

fn sort_lists(changes: &mut Value, fresh: &mut Fresh<'_>) -> Result<()> {
    if let Some(Value::Object(tables)) = changes.get_mut("db") {
        for table in tables.values_mut() {
            if let Value::Object(lists) = table {
                for list in lists.values_mut() {
                    sort_list(list, fresh)?;
                }
            }
        }
    }
    if let Some(Value::Object(lists)) = changes.get_mut("files") {
        for list in lists.values_mut() {
            sort_list(list, fresh)?;
        }
    }
    Ok(())
}

/// Rewrites fresh ids and current times in the answer and the changes, and sorts the changes'
/// lists. The answer is numbered first; its ids then help order the rows.
fn normalize_with(
    known: &HashSet<String>,
    from_ms: f64,
    to_ms: f64,
    outcome: &mut Value,
    changes: &mut Value,
) -> Result<()> {
    let mut fresh = Fresh {
        known,
        from_ms: from_ms.floor(),
        to_ms: to_ms.ceil(),
        numbers: BTreeMap::new(),
        assign: true,
        collisions: Vec::new(),
    };
    fresh.value(outcome);
    let collisions = std::mem::take(&mut fresh.collisions);
    fresh.assign = false;
    sort_lists(changes, &mut fresh)?;
    // Masked ids all read `<uuid>`: keys that meet there are not lost in the numbered pass.
    fresh.collisions = collisions;
    fresh.assign = true;
    fresh.value(changes);
    if !fresh.collisions.is_empty() {
        bail!(
            "keys that read the same once normalized: {:?}",
            fresh.collisions
        );
    }
    Ok(())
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

/// The file prepare-recording.sh leaves in a scratch folder. The harness takes no other.
pub const SCRATCH_MARKER: &str = ".organon-next-scratch";

struct Tree {
    label: String,
    root: PathBuf,
    /// The starting copy; `None` when the folder did not exist.
    pristine: Option<PathBuf>,
    baseline: BTreeMap<String, Entry>,
}

fn named(path: &Path, names: &[&str]) -> bool {
    path.components()
        .any(|c| c.as_os_str().to_str().is_some_and(|s| names.contains(&s)))
}

/// The harness deletes and rewrites what it watches, so it takes only a scratch copy made by
/// prepare-recording.sh (`<scratch>/data/host.db`, with `<scratch>/.organon-next-scratch`):
/// - the database is under no `.organon` or `.paradev` folder;
/// - the scratch folder is not a home folder;
/// - each watched folder is inside the scratch folder, outside `data/`, under no `.paradev`
///   folder, and apart from the other watched folders; its name is plain.
fn guard(config: &Config) -> Result<()> {
    let db = config
        .db
        .canonicalize()
        .with_context(|| format!("no database at {}", config.db.display()))?;
    if named(&db, &[".organon", ".paradev"]) {
        bail!(
            "{} is under .organon or .paradev: use a scratch copy",
            db.display()
        );
    }
    let data = db.parent().context("the database has no folder")?;
    let scratch = data
        .parent()
        .context("the database's folder has no folder")?;
    if !scratch.join(SCRATCH_MARKER).is_file() {
        bail!(
            "{} has no {SCRATCH_MARKER}: only prepare-recording.sh's scratch folders are taken",
            scratch.display()
        );
    }
    if [".organon", ".paradev", ".claude"]
        .iter()
        .any(|n| std::fs::symlink_metadata(scratch.join(n)).is_ok())
    {
        bail!("{} looks like a home folder", scratch.display());
    }
    let mut taken: Vec<PathBuf> = Vec::new();
    for (label, root) in &config.trees {
        let plain_label = !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let plain = root.is_absolute()
            && root
                .components()
                .all(|c| !matches!(c, std::path::Component::ParentDir));
        // The folder may not exist yet: the nearest one that does is resolved, the rest kept.
        let real = root.ancestors().find(|p| p.exists()).and_then(|existing| {
            let rest = root.strip_prefix(existing).ok()?;
            Some(existing.canonicalize().ok()?.join(rest))
        });
        let Some(real) = real.filter(|r| {
            plain_label
                && plain
                && r.starts_with(scratch)
                && r != scratch
                && !r.starts_with(data)
                && !data.starts_with(r)
                && !named(r, &[".paradev"])
        }) else {
            bail!(
                "folder {label} ({}) is not a plain folder inside {}, outside its data folder",
                root.display(),
                scratch.display()
            );
        };
        if taken
            .iter()
            .any(|t| t.starts_with(&real) || real.starts_with(t))
        {
            bail!(
                "folder {label} ({}) overlaps another folder",
                root.display()
            );
        }
        taken.push(real);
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
    ignore_tables: BTreeSet<String>,
    only_rows: BTreeMap<String, String>,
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
        let started = Self::take(config, &work);
        if started.is_err() {
            let _ = remove_any(&work);
        }
        started
    }

    fn take(config: Config, work: &Path) -> Result<Self> {
        std::fs::create_dir_all(work.join("trees"))?;
        let copy = work.join("host.db");
        let conn = Connection::open_with_flags(
            &config.db,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("open {}", config.db.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // The bundled SQLite starts with foreign keys on. Restoring deletes and inserts whole
        // tables: with them on, a cascade would empty the child tables, and a child restored
        // before its parent would fail.
        conn.pragma_update(None, "foreign_keys", false)?;
        conn.execute("vacuum into ?1", [copy.to_string_lossy()])?;
        conn.execute("attach database ?1 as baseline", [copy.to_string_lossy()])?;
        let baseline = dump(&conn, "baseline")?;
        for (name, text) in &config.only_rows {
            let found = baseline
                .get(name)
                .is_some_and(|t| t.rows.keys().any(|k| k.contains(text.as_str())));
            if !found {
                bail!(
                    "onlyRows: no row of {name} has {text} in its key, so nothing would be compared"
                );
            }
        }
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
            work: work.to_owned(),
            baseline,
            trees,
            known,
            settle: Duration::from_millis(config.settle_ms),
            ignore_events: config.ignore_events,
            ignore_tables: config.ignore_tables,
            only_rows: config.only_rows,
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
        let mut db = diff_db(&self.baseline, &now);
        db.retain(|table, _| {
            !self.ignore_tables.contains(table) && !self.only_rows.contains_key(table)
        });
        for (name, text) in &self.only_rows {
            let pick = |dump: &Dump| -> Dump {
                dump.get(name)
                    .map(|table| {
                        let rows = table
                            .rows
                            .iter()
                            .filter(|(key, _)| key.contains(text.as_str()))
                            .map(|(key, row)| (key.clone(), row.clone()))
                            .collect();
                        let columns = table.columns.clone();
                        let rowid_alias = table.rowid_alias;
                        (
                            name.clone(),
                            Table {
                                columns,
                                rowid_alias,
                                rows,
                            },
                        )
                    })
                    .into_iter()
                    .collect()
            };
            db.extend(diff_db(&pick(&self.baseline), &pick(&now)));
        }
        Ok(json!({ "db": db, "files": files }))
    }

    /// An error naming what changed when the state is not the starting one.
    pub fn ensure_unchanged(&self, when: &str) -> Result<()> {
        let changes = self.capture()?;
        if changes != json!({ "db": {}, "files": {} }) {
            bail!("{when}: {changes}");
        }
        Ok(())
    }

    /// Back to the starting state: the tables that differ, and every folder, even when one
    /// of them fails. Checked afterwards: the next call must start from the same place.
    pub fn restore(&mut self) -> Result<()> {
        let db = dump(&self.conn, "main").and_then(|now| {
            let changed: Vec<String> = diff_db(&self.baseline, &now).keys().cloned().collect();
            if changed.is_empty() {
                return Ok(());
            }
            restore_tables(&mut self.conn, &changed, &self.baseline)
        });
        let mut trees = Ok(());
        for tree in &self.trees {
            let restored = remove_any(&tree.root).and_then(|()| match &tree.pristine {
                Some(pristine) => copy_tree(pristine, &tree.root),
                None => Ok(()),
            });
            if trees.is_ok() {
                trees = restored;
            }
        }
        db.context("restore the database")?;
        trees.context("restore the folders")?;
        self.ensure_unchanged("the starting state did not come back")
    }

    /// Runs a call's setup SQL on the restored database, in one transaction.
    pub fn setup(&mut self, statements: &[String]) -> Result<()> {
        if statements.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for statement in statements {
            tx.execute_batch(statement)
                .with_context(|| format!("setup: {statement}"))?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A hash of the starting state. A replay must start where its recording started.
    pub fn fingerprint(&self) -> String {
        use sha2::Digest;
        let mut hash = sha2::Sha256::new();
        for (name, table) in &self.baseline {
            hash.update(json!([name, table.columns]).to_string());
            for (key, row) in &table.rows {
                hash.update(json!([key, row]).to_string());
            }
        }
        for tree in &self.trees {
            for (rel, e) in &tree.baseline {
                hash.update(json!([tree.label, rel, e.json]).to_string());
            }
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Ids in the starting state are not fresh.
    pub fn is_known(&self, id: &str) -> bool {
        self.known.contains(id)
    }

    /// Rewrites fresh ids and current times in the answer and the changes, and puts the
    /// changes' lists in a stable order. Ids in the starting state, in the call's input and in
    /// `also_known` (ids both recording runs wrote) are not fresh.
    pub fn normalize(
        &self,
        outcome: &mut Value,
        changes: &mut Value,
        input: Option<&Value>,
        also_known: &[String],
        window: (f64, f64),
    ) -> Result<()> {
        let mut known = self.known.clone();
        known.extend(also_known.iter().cloned());
        if let Some(input) = input {
            uuids_in(input, &mut known);
        }
        normalize_with(&known, window.0, window.1, outcome, changes)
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

    /// Restores the starting state and removes the copies. When the restore fails, the copies
    /// stay, to restore by hand.
    pub fn finish(mut self) -> Result<()> {
        self.restore()
            .with_context(|| format!("the starting copies are kept in {}", self.work.display()))?;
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
        std::fs::write(dir.path().join(SCRATCH_MARKER), "")?;
        let db = dir.path().join("data/host.db");
        Connection::open(&db)?.execute_batch(
            "pragma journal_mode = wal;
             create table settings (id integer primary key, mode text, updated_at integer);
             create table tags (scope text not null, tag text not null, color text,
                 primary key (scope, tag));
             create table things (id text primary key, label text, created_at integer);
             create table children (id integer primary key,
                 thing_id text not null references things(id) on delete cascade);
             insert into settings values (1, 'none', 1);
             insert into tags values ('s', 'b', null), ('s', 'a', 'red');
             insert into things values ('0b0e3f4c-1111-4222-8333-944455556666', 'old', 1);
             insert into children values (1, '0b0e3f4c-1111-4222-8333-944455556666');",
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
            ignore_tables: BTreeSet::new(),
            only_rows: BTreeMap::new(),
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

    /// Another connection with foreign keys on, as the hosts have.
    fn host(db: &Path) -> Result<Connection> {
        let conn = Connection::open(db)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(conn)
    }

    #[test]
    fn captures_rows_and_files_a_call_changed_then_restores_them() -> Result<()> {
        let (dir, config) = setup()?;
        let db = config.db.clone();
        let tree = dir.path().join("tree");
        let mut harness = Harness::start(config)?;
        assert_eq!(harness.capture()?, json!({ "db": {}, "files": {} }));

        let order_before = rows(&db, "select tag from tags order by rowid")?;
        host(&db)?.execute_batch(
            "update settings set mode = 'custom', updated_at = 2 where id = 1;
             delete from tags where tag = 'b'; insert into tags values ('s', 'b', null);
             insert into things values ('fresh', 'new', 3);",
        )?;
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
    fn a_real_that_is_not_finite_is_not_null() {
        assert_eq!(
            cell(ValueRef::Real(f64::INFINITY)),
            json!({ "real": "inf" })
        );
        assert_eq!(cell(ValueRef::Real(f64::NAN)), json!({ "real": "NaN" }));
        assert_eq!(cell(ValueRef::Real(1.5)), json!(1.5));
    }

    #[test]
    fn ignored_tables_are_restored_but_not_compared() -> Result<()> {
        let (_dir, mut config) = setup()?;
        config.ignore_tables = BTreeSet::from(["tags".to_owned()]);
        let db = config.db.clone();
        let mut harness = Harness::start(config)?;
        host(&db)?.execute("update tags set color = 'blue'", [])?;
        assert_eq!(harness.capture()?, json!({ "db": {}, "files": {} }));
        harness.restore()?;
        assert_eq!(
            rows(&db, "select coalesce(color, '-') from tags order by rowid")?,
            ["-", "red"]
        );
        harness.finish()
    }

    #[test]
    fn only_rows_keeps_the_other_rows_of_a_table_out() -> Result<()> {
        let (_dir, mut config) = setup()?;
        let db = config.db.clone();
        host(&db)?.execute("insert into things values ('fix-0', 'fixture', 1)", [])?;
        config.only_rows = BTreeMap::from([("things".to_owned(), "fix-".to_owned())]);
        let harness = Harness::start(config)?;
        host(&db)?.execute_batch(
            "update things set label = 'sweep'; insert into things values ('fix-1', 'call', 2);
             insert into things values ('other', 'sweep', 3);",
        )?;
        let changes = harness.capture()?;
        assert_eq!(changes["db"]["things"]["added"][0]["id"], json!("fix-1"));
        assert_eq!(
            changes["db"]["things"]["added"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            changes["db"]["things"]["changed"][0]["key"],
            json!(["fix-0"])
        );
        assert_eq!(
            changes["db"]["things"]["changed"].as_array().map(Vec::len),
            Some(1)
        );
        harness.finish()?;

        let (_dir, mut config) = setup()?;
        config.only_rows = BTreeMap::from([("things".to_owned(), "absent-".to_owned())]);
        assert!(Harness::start(config).is_err());
        Ok(())
    }

    #[test]
    fn setup_sql_runs_and_the_restore_undoes_it() -> Result<()> {
        let (_dir, config) = setup()?;
        let db = config.db.clone();
        let mut harness = Harness::start(config)?;
        harness.setup(&["update settings set mode = 'set up'".to_owned()])?;
        assert_eq!(rows(&db, "select mode from settings")?, ["set up"]);
        assert!(harness.setup(&["not sql".to_owned()]).is_err());
        harness.restore()?;
        assert_eq!(rows(&db, "select mode from settings")?, ["none"]);
        harness.finish()
    }

    #[test]
    fn restoring_a_parent_keeps_its_children() -> Result<()> {
        let (_dir, config) = setup()?;
        let db = config.db.clone();
        let mut harness = Harness::start(config)?;
        // A changed parent: restoring deletes and inserts it again, which must not cascade.
        host(&db)?.execute("update things set label = 'renamed'", [])?;
        harness.restore()?;
        assert_eq!(rows(&db, "select thing_id from children")?.len(), 1);
        // A cascade the call made: the child comes back although it sorts before its parent.
        host(&db)?.execute("delete from things", [])?;
        assert!(rows(&db, "select thing_id from children")?.is_empty());
        harness.restore()?;
        assert_eq!(rows(&db, "select thing_id from children")?.len(), 1);
        harness.finish()
    }

    #[test]
    fn only_folders_in_a_marked_scratch_folder_are_taken() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let scratch = dir.path().join("scratch");
        let data = scratch.join("data");
        std::fs::create_dir_all(&data)?;
        std::fs::create_dir_all(dir.path().join("elsewhere"))?;
        Connection::open(data.join("host.db"))?.execute_batch("create table t (id integer)")?;
        let config = |trees: &[(&str, PathBuf)]| Config {
            db: data.join("host.db"),
            trees: trees
                .iter()
                .map(|(l, p)| ((*l).to_owned(), p.clone()))
                .collect(),
            settle_ms: 0,
            ignore_events: BTreeSet::new(),
            ignore_tables: BTreeSet::new(),
            only_rows: BTreeMap::new(),
        };
        let claude = scratch.join("home/.claude");
        assert!(
            guard(&config(&[("claude", claude.clone())])).is_err(),
            "no marker"
        );
        std::fs::write(scratch.join(SCRATCH_MARKER), "")?;
        assert!(guard(&config(&[("claude", claude.clone())])).is_ok());
        for outside in [
            dir.path().join("elsewhere"),
            scratch.clone(),
            data.clone(),
            data.join("inside"),
            scratch.join("home/../../elsewhere"),
            scratch.join("home/.paradev"),
            PathBuf::from("relative"),
        ] {
            assert!(
                guard(&config(&[("t", outside.clone())])).is_err(),
                "{outside:?}"
            );
        }
        for label in ["", "../up", "/abs", "a b"] {
            assert!(
                guard(&config(&[(label, claude.clone())])).is_err(),
                "{label:?}"
            );
        }
        let nested = [("a", scratch.join("home")), ("b", claude.clone())];
        assert!(guard(&config(&nested)).is_err(), "nested folders");
        // A home folder is never a scratch folder, marker or not.
        std::fs::create_dir(scratch.join(".claude"))?;
        assert!(
            guard(&config(&[("claude", claude)])).is_err(),
            "home folder"
        );
        Ok(())
    }

    #[test]
    fn a_database_under_organon_or_paradev_is_refused() -> Result<()> {
        for name in [".organon", ".paradev"] {
            let dir = tempfile::tempdir()?;
            let scratch = dir.path().join(name).join("scratch");
            std::fs::create_dir_all(scratch.join("data"))?;
            std::fs::write(scratch.join(SCRATCH_MARKER), "")?;
            let db = scratch.join("data/host.db");
            Connection::open(&db)?.execute_batch("create table t (id integer)")?;
            let config = Config {
                db,
                trees: BTreeMap::new(),
                settle_ms: 0,
                ignore_events: BTreeSet::new(),
                ignore_tables: BTreeSet::new(),
                only_rows: BTreeMap::new(),
            };
            assert!(guard(&config).is_err(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_fifo_in_a_folder_is_an_error_not_a_hang() -> Result<()> {
        let (dir, config) = setup()?;
        let made = std::process::Command::new("mkfifo")
            .arg(dir.path().join("tree/pipe"))
            .status()?;
        assert!(made.success());
        assert!(Harness::start(config).is_err());
        assert!(
            !dir.path()
                .join(format!("data/effects-baseline-{}", std::process::id()))
                .exists(),
            "a failed start leaves no copy behind"
        );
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
    fn a_repository_is_compared_by_what_git_reads_not_by_its_bytes() -> Result<()> {
        let (dir, config) = setup()?;
        let repo = dir.path().join("tree");
        let git = |args: &[&str]| -> Result<()> {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()?
                .status;
            anyhow::ensure!(status.success(), "git {args:?} failed");
            Ok(())
        };
        git(&["init", "-q", "-b", "main"])?;
        git(&["add", "a.txt"])?;
        git(&["commit", "-qm", "init"])?;
        let harness = Harness::start(config)?;
        // The index is written again with other file times: the same entries for git.
        git(&["read-tree", "HEAD"])?;
        assert_eq!(harness.capture()?["files"], json!({}));
        std::fs::write(repo.join("b.txt"), "new")?;
        git(&["add", "b.txt"])?;
        let files = harness.capture()?["files"].clone();
        assert_eq!(files["added"][0]["path"], "fix/b.txt");
        assert_eq!(files["changed"][0]["path"], "fix/.git");
        let index = files["changed"][0]["after"]["index"]
            .as_str()
            .unwrap_or_default();
        assert!(index.contains("\tb.txt\n"), "{index}");
        // The rest of .git is still compared by its bytes: a lock left behind shows.
        std::fs::write(repo.join(".git/index.lock"), "")?;
        std::fs::write(repo.join(".git/info/exclude"), "*.log\n")?;
        let files = harness.capture()?["files"].clone();
        assert!(
            files["added"].to_string().contains("fix/.git/index.lock"),
            "{files}"
        );
        assert!(
            files["changed"]
                .to_string()
                .contains("fix/.git/info/exclude"),
            "{files}"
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

    const FROM: f64 = 1_789_000_000_000.0;
    const TO: f64 = 1_789_000_001_000.0;
    const KNOWN: &str = "0b0e3f4c-1111-4222-8333-944455556666";
    const ID: &str = "7d1f8a2e-5b3c-4d6e-8f90-a1b2c3d4e5f6";
    const OTHER: &str = "11111111-2222-4333-8444-555555555555";

    fn normalized(outcome: Value, changes: Value) -> Result<(Value, Value)> {
        let known = HashSet::from([KNOWN.to_owned()]);
        let (mut outcome, mut changes) = (outcome, changes);
        normalize_with(&known, FROM, TO, &mut outcome, &mut changes)?;
        Ok((outcome, changes))
    }

    #[test]
    fn fresh_ids_are_numbered_across_the_answer_and_the_rows() -> Result<()> {
        let (outcome, changes) = normalized(
            json!({ "id": ID, "parent": KNOWN }),
            json!({
                "db": { "things": { "added": [
                    { "id": OTHER, "label": "b", "created_at": 1_789_000_000_500_i64 },
                    { "id": ID, "label": "a", "created_at": 1_789_000_000_400_i64 },
                ] } },
                "files": { "added": [{ "path": format!("fix/{ID}.png") }] },
                "events": [],
            }),
        )?;
        assert_eq!(outcome["id"], "<uuid-1>");
        assert_eq!(outcome["parent"], KNOWN);
        let added = &changes["db"]["things"]["added"];
        assert_eq!(added[0]["id"], "<uuid-1>");
        assert_eq!(added[1]["id"], "<uuid-2>");
        assert_eq!(added[0]["created_at"], "<now:int>");
        assert_eq!(changes["files"]["added"][0]["path"], "fix/<uuid-1>.png");
        Ok(())
    }

    #[test]
    fn ids_are_numbered_in_key_order() -> Result<()> {
        let a = normalized(json!({ "id": ID, "parentId": OTHER }), json!({}))?;
        let b = normalized(json!({ "parentId": OTHER, "id": ID }), json!({}))?;
        assert_eq!(a.0, b.0);
        assert_eq!(a.0["id"], "<uuid-1>");
        Ok(())
    }

    #[test]
    fn rows_the_answer_tells_apart_are_ordered_by_it() -> Result<()> {
        // Equal but for their ids; the answer numbered those ids first.
        let (_, changes) = normalized(
            json!({ "ids": [OTHER, ID] }),
            json!({ "db": { "t": { "added": [{ "id": ID }, { "id": OTHER }] } } }),
        )?;
        assert_eq!(
            changes["db"]["t"]["added"],
            json!([{ "id": "<uuid-1>" }, { "id": "<uuid-2>" }])
        );
        Ok(())
    }

    #[test]
    fn rows_that_differ_only_by_fresh_ids_are_an_error() {
        let changes = json!({ "db": { "t": { "added": [{ "id": ID }, { "id": OTHER }] } } });
        assert!(normalized(json!(null), changes).is_err());
    }

    #[test]
    fn keys_that_meet_once_normalized_are_an_error() {
        let outcome = json!({ "1789000000100": 1, "1789000000200": 2 });
        assert!(normalized(outcome, json!({})).is_err());
    }

    #[test]
    fn times_keep_how_they_are_stored() -> Result<()> {
        let (outcome, _) = normalized(
            json!({
                "at": 1_788_000_000_000_i64,
                "int": 1_789_000_000_001_i64,
                "real": 1_789_000_000_001.5,
                "text": "1789000000999",
                "revision": "1789000000999.25:12",
                "old": "1788000000000:12",
                "order": 3,
            }),
            json!({}),
        )?;
        assert_eq!(
            outcome,
            json!({
                "at": 1_788_000_000_000_i64,
                "int": "<now:int>",
                "real": "<now:real>",
                "text": "<now:text>",
                "revision": "<now>:12",
                "old": "1788000000000:12",
                "order": 3,
            })
        );
        Ok(())
    }
}
