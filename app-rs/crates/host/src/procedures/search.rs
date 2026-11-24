//! `filesystem.searchFiles` (trpc/router/filesystem, workspace-fs `search.ts`): files ranked by
//! VS Code's fuzzy scorer (`crate::fuzzy`), over the search index.

use regex::Regex;
use serde_json::{Value, json};

use super::filesystem::{IndexEntry, blocking, normalize_absolute, search_index, workspace_root};
use super::{Answer, Ctx, read_db};
use crate::js;
use crate::trpc::{Call, Output};

/// `MAX_SEARCH_RESULTS` (search.ts).
const MAX_SEARCH_RESULTS: f64 = 500.0;

/// `normalizePathForGlob` (search.ts).
fn normalize_for_glob(input: &str) -> String {
    let mut out = input.replace('\\', "/");
    if let Some(rest) = out.strip_prefix("./") {
        out = rest.to_owned();
    }
    if let Some(rest) = out.strip_prefix('/') {
        out = rest.to_owned();
    }
    out
}

/// `parseGlobPatterns` (search.ts): comma-separated, trimmed, a leading `!` dropped.
fn parse_globs(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(js::trim)
        .filter(|p| !p.is_empty())
        .map(|p| p.strip_prefix('!').unwrap_or(p).to_owned())
        .filter(|p| !p.is_empty())
        .collect()
}

/// JS `.` without the `s` flag: anything but a line terminator.
macro_rules! JS_ANY {
    () => {
        r"[^\n\r\u{2028}\u{2029}]"
    };
}

/// `globToRegExp` (search.ts), with `normalizeGlobPattern`. JS matches `?` against one UTF-16
/// unit, so it never matches an astral char alone; `PathFilter::astral_safe` covers the rest.
fn glob_to_regex(pattern: &str) -> Option<Regex> {
    let mut glob = normalize_for_glob(pattern);
    if glob.ends_with('/') {
        glob.push_str("**");
    }
    if !glob.contains('/') {
        glob = format!("**/{glob}");
    }
    let chars: Vec<char> = glob.chars().collect();
    let mut regex = String::from("^");
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' if chars.get(i + 1) == Some(&'*') => {
                if chars.get(i + 2) == Some(&'/') {
                    regex.push_str(concat!("(?:", JS_ANY!(), "*/)?"));
                    i += 3;
                } else {
                    regex.push_str(concat!(JS_ANY!(), "*"));
                    i += 2;
                }
            }
            '*' => {
                regex.push_str("[^/]*");
                i += 1;
            }
            '?' => {
                regex.push_str(r"[^/\u{10000}-\u{10FFFF}]");
                i += 1;
            }
            c => {
                regex.push_str(&regex::escape(&c.to_string()));
                i += 1;
            }
        }
    }
    regex.push('$');
    Regex::new(&regex).ok()
}

struct PathFilter {
    include: Vec<Regex>,
    exclude: Vec<Regex>,
    /// A `?` in a pattern: JS can match `??` against one astral char, which these regexes cannot.
    question: bool,
}

impl PathFilter {
    fn new(include: &str, exclude: &str) -> Option<Self> {
        let compile = |s: &str| {
            parse_globs(s)
                .iter()
                .map(|g| glob_to_regex(g))
                .collect::<Option<Vec<_>>>()
        };
        let question = parse_globs(include)
            .iter()
            .chain(&parse_globs(exclude))
            .any(|g| g.contains('?'));
        Some(Self {
            include: compile(include)?,
            exclude: compile(exclude)?,
            question,
        })
    }

    /// False when the regexes could disagree with JS on this path.
    fn astral_safe(&self, relative: &str) -> bool {
        !self.question || relative.chars().all(|c| (c as u32) < 0x10000)
    }

    /// `matchesPathFilters` (search.ts).
    fn matches(&self, relative: &str) -> bool {
        let path = normalize_for_glob(relative);
        (self.include.is_empty() || self.include.iter().any(|r| r.is_match(&path)))
            && !self.exclude.iter().any(|r| r.is_match(&path))
    }
}

/// A key of the input: `Ok(None)` when absent, `Err` when the meta is the original's to read.
fn optional(call: &Call, key: &str) -> Result<Option<Value>, ()> {
    Ok(super::input::plain(call)?.and_then(|mut i| i.as_object_mut()?.remove(key)))
}

/// An optional input of one JSON type: `Ok(None)` when absent, `Err` for another type.
fn optional_str(call: &Call, key: &str) -> Result<Option<String>, ()> {
    match optional(call, key)? {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(()),
    }
}

/// `safeSearchLimit`: `max(1, min(limit ?? 20, 500))`.
fn safe_limit_f64(limit: Option<f64>) -> f64 {
    limit.unwrap_or(20.0).clamp(1.0, MAX_SEARCH_RESULTS)
}

/// The count `slice(0, safeSearchLimit(limit))` keeps: `slice` truncates.
fn safe_limit(limit: Option<f64>) -> usize {
    safe_limit_f64(limit).trunc() as usize
}

/// An optional number input: `Ok(None)` when absent, `Err` for anything but a JSON number.
fn optional_number(call: &Call, key: &str) -> Result<Option<f64>, ()> {
    match optional(call, key)? {
        None => Ok(None),
        Some(v) => v.as_f64().map(Some).ok_or(()),
    }
}

/// An optional boolean input, `default` when absent.
fn optional_bool(call: &Call, key: &str, default: bool) -> Result<bool, ()> {
    match optional(call, key)? {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(b),
        Some(_) => Err(()),
    }
}

/// The root a search runs in: a workspace's worktree or a project's repository, exactly one.
async fn search_root(
    ctx: &Ctx,
    workspace: Option<String>,
    project: Option<String>,
) -> Option<String> {
    match (workspace, project) {
        (Some(id), None) if !id.is_empty() => workspace_root(ctx, id).await,
        (None, Some(id)) if !id.is_empty() => read_db(ctx, move |conn| {
            conn.query_row(
                "select \"repo_path\" from \"projects\" where (\"projects\".\"id\" = ?1 and \"projects\".\"deleted_at\" is null) limit 1",
                [id],
                |r| r.get::<_, String>(0),
            )
        })
        .await,
        _ => None,
    }
}

pub async fn search_files(ctx: Ctx, call: Call) -> Answer {
    let (Ok(workspace), Ok(project), Ok(include), Ok(exclude)) = (
        optional_str(&call, "workspaceId"),
        optional_str(&call, "projectId"),
        optional_str(&call, "includePattern"),
        optional_str(&call, "excludePattern"),
    ) else {
        return Answer::Original;
    };
    let Some(query) = optional(&call, "query")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_owned))
    else {
        return Answer::Original;
    };
    let (Ok(include_hidden), Ok(limit)) = (
        optional_bool(&call, "includeHidden", false),
        optional_number(&call, "limit"),
    ) else {
        return Answer::Original;
    };
    if workspace.as_deref().is_some_and(|w| !w.is_empty())
        == project.as_deref().is_some_and(|p| !p.is_empty())
    {
        return Answer::Original;
    }
    let trimmed = js::trim(&query).to_owned();
    if trimmed.is_empty() {
        return Answer::Value(Output::json(json!({ "matches": [] })));
    }
    let Some(root) = search_root(&ctx, workspace, project)
        .await
        .and_then(|r| normalize_absolute(&r))
    else {
        return Answer::Original;
    };
    let query = normalize_for_glob(&trimmed);
    if query.is_empty() {
        return Answer::Value(Output::json(json!({ "matches": [] })));
    }
    let Some(filter) = PathFilter::new(
        include.as_deref().unwrap_or(""),
        exclude.as_deref().unwrap_or(""),
    ) else {
        return Answer::Original;
    };
    let ranked = blocking({
        let root = root.clone();
        move || {
            let index: Vec<IndexEntry> = search_index(&root, include_hidden)?;
            if !index.iter().all(|entry| filter.astral_safe(&entry.0)) {
                return None;
            }
            rank(&index, &filter, &query, safe_limit(limit))
        }
    })
    .await;
    let Some(ranked) = ranked else {
        return Answer::Original;
    };
    let matches: Vec<Value> = ranked
        .into_iter()
        .map(|(relative, name, score)| {
            json!({
                "absolutePath": normalize_absolute(&crate::node_path::join(&[&root, &relative])),
                "relativePath": relative,
                "name": name,
                "kind": "file",
                "score": score,
            })
        })
        .collect();
    Answer::Value(Output::json(json!({ "matches": matches })))
}

/// The scoring and ordering in `searchFiles` (search.ts). `None` where Rust cannot be sure to
/// match the original:
/// - its `FuzzyScorerCache` keys on label + description with no separator, so two items whose
///   name and folder run together the same (`src/foo`, `rc/foos`) share the score of whichever
///   the original scored first, and its index order (fast-glob, patched by the watcher) is not
///   ours;
/// - `sort_by` panics on a comparator that is not a total order, where V8's sort carries on;
/// - two items in or at the edge of the answer that compare equal (`README.md`, `readme.md`).
fn rank(
    index: &[IndexEntry],
    filter: &PathFilter,
    query: &str,
    limit: usize,
) -> Option<Vec<(String, String, i64)>> {
    let prepared = crate::fuzzy::prepare_query(query);
    let items: Vec<(&IndexEntry, crate::fuzzy::Item)> = index
        .iter()
        .filter(|entry| filter.matches(&entry.0))
        .map(|entry| (entry, item(entry)))
        .collect();
    let mut keys = std::collections::HashSet::with_capacity(items.len());
    for (_, item) in &items {
        if !keys.insert(format!(
            "{}{}",
            item.label,
            item.description.as_deref().unwrap_or("")
        )) {
            return None;
        }
    }
    let mut scored: Vec<(&IndexEntry, crate::fuzzy::Item, crate::fuzzy::ItemScore)> = items
        .into_iter()
        .filter_map(|(entry, item)| {
            let score = crate::fuzzy::score_item_fuzzy(&item, &prepared, true);
            (score.score > 0).then_some((entry, item, score))
        })
        .collect();
    let compare =
        |a: &(&IndexEntry, crate::fuzzy::Item, crate::fuzzy::ItemScore),
         b: &(&IndexEntry, crate::fuzzy::Item, crate::fuzzy::ItemScore)| {
            crate::fuzzy::compare_item_scores(&a.1, &a.2, &b.1, &b.2, &prepared)
        };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scored.sort_by(compare))).ok()?;
    // Items the comparator cannot tell apart keep index order, and ours is not the original's
    // (fast-glob's walk, then watcher patches). A tie inside the answer, or across its edge,
    // goes to the original.
    if scored
        .windows(2)
        .take(limit)
        .any(|pair| compare(&pair[0], &pair[1]) == std::cmp::Ordering::Equal)
    {
        return None;
    }
    Some(
        scored
            .into_iter()
            .take(limit)
            .map(|(entry, _, score)| (entry.0.clone(), entry.1.clone(), score.score))
            .collect(),
    )
}

/// `searchEntryAccessor`: label = name, description = parent folder (or none), path = relative.
fn item(entry: &IndexEntry) -> crate::fuzzy::Item {
    let (relative, name) = entry;
    let dir = relative
        .len()
        .checked_sub(name.len() + 1)
        .map(|end| relative[..end].to_owned());
    crate::fuzzy::Item {
        label: name.clone(),
        description: dir.filter(|d| !d.is_empty()),
        path: relative.clone(),
    }
}

/// `KEYWORD_SEARCH_*` and `MAX_KEYWORD_FILE_SIZE_BYTES` (search.ts).
const CANDIDATE_MULTIPLIER: f64 = 4.0;
const RIPGREP_BUFFER_BYTES: usize = 10 * 1024 * 1024;
const MAX_PREVIEW_LENGTH: usize = 160;

/// `DEFAULT_IGNORE_PATTERNS` (search.ts), passed to ripgrep as `!` globs.
const DEFAULT_IGNORE_PATTERNS: [&str; 23] = [
    "**/node_modules/**",
    "**/.git/**",
    "**/dist/**",
    "**/build/**",
    "**/.next/**",
    "**/.turbo/**",
    "**/coverage/**",
    "**/.cache/**",
    "**/.parcel-cache/**",
    "**/.vite/**",
    "**/.svelte-kit/**",
    "**/.vercel/**",
    "**/target/**",
    "**/out/**",
    "**/.venv/**",
    "**/vendor/**",
    "**/.gradle/**",
    "**/.pnpm-store/**",
    "**/.yarn/**",
    "**/.worktrees/**",
    "**/.claude/worktrees/**",
    "**/.conductor/**",
    "**/*.tsbuildinfo",
];

/// The arguments `searchContentWithRipgrep` (search.ts) gives `rg`.
fn ripgrep_args(query: &str, include_hidden: bool, include: &str, exclude: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--json",
        "--line-number",
        "--column",
        "--fixed-strings",
        "--smart-case",
        "--no-messages",
        "--max-filesize",
        "1024K",
        "--max-count",
        "3",
    ]
    .map(str::to_owned)
    .to_vec();
    if include_hidden {
        args.extend(["--hidden".to_owned(), "--no-ignore".to_owned()]);
    }
    for pattern in DEFAULT_IGNORE_PATTERNS {
        args.extend(["--glob".to_owned(), format!("!{pattern}")]);
    }
    for pattern in parse_globs(include) {
        args.extend(["--glob".to_owned(), normalize_for_glob(&pattern)]);
    }
    for pattern in parse_globs(exclude) {
        args.extend([
            "--glob".to_owned(),
            format!("!{}", normalize_for_glob(&pattern)),
        ]);
    }
    args.extend([query.to_owned(), ".".to_owned()]);
    args
}

/// Runs ripgrep as `execFile` would: `Some(stdout)` on exit 0, `Some("")` on exit 1 (no match),
/// `None` where the original falls back to its scan (spawn error, other exits, over `maxBuffer`).
async fn run_ripgrep(root: &str, args: Vec<String>) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut child = tokio::process::Command::new("rg")
        .args(args)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdout = Vec::new();
    child
        .stdout
        .take()?
        .take(RIPGREP_BUFFER_BYTES as u64 + 1)
        .read_to_end(&mut stdout)
        .await
        .ok()?;
    if stdout.len() > RIPGREP_BUFFER_BYTES {
        return None;
    }
    match child.wait().await.ok()?.code()? {
        0 => Some(String::from_utf8_lossy(&stdout).into_owned()),
        1 => Some(String::new()),
        _ => None,
    }
}

/// One match before ranking: relative path, name, line, column and preview.
struct ContentMatch {
    absolute: String,
    relative: String,
    name: String,
    line: Value,
    column: u64,
    preview: String,
}

/// `formatPreviewLine` (search.ts): trimmed, cut to 160 UTF-16 units. `None` when the cut
/// would split a surrogate pair, which only a JS string can hold.
fn preview_line(line: &str) -> Option<String> {
    let line = js::trim(line);
    if line.encode_utf16().count() <= MAX_PREVIEW_LENGTH {
        return Some(line.to_owned());
    }
    let mut units = 0;
    let mut out = String::new();
    for c in line.chars() {
        let width = c.len_utf16();
        if units + width > MAX_PREVIEW_LENGTH - 3 {
            if units < MAX_PREVIEW_LENGTH - 3 {
                return None;
            }
            break;
        }
        units += width;
        out.push(c);
    }
    out.push_str("...");
    Some(out)
}

/// The `match` lines of `rg --json` as `searchContentWithRipgrep` reads them, at most
/// `max_candidates`, deduplicated by path, line and column. `None` for what Rust cannot copy.
fn parse_ripgrep(stdout: &str, root: &str, max_candidates: usize) -> Option<Vec<ContentMatch>> {
    let mut matches = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in stdout
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
    {
        if raw.is_empty() || matches.len() >= max_candidates {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if parsed.get("type").and_then(Value::as_str) != Some("match") {
            continue;
        }
        let Some(data) = parsed.get("data").filter(|d| d.is_object()) else {
            continue;
        };
        let relative = match data
            .get("path")
            .and_then(|p| p.get("text"))
            .and_then(Value::as_str)
        {
            Some(text) if !text.is_empty() => text.to_owned(),
            _ => continue,
        };
        let line = data
            .get("line_number")
            .filter(|n| n.is_number())
            .cloned()
            .unwrap_or(json!(1));
        let text = data
            .get("lines")
            .and_then(|l| l.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let column = match data
            .get("submatches")
            .and_then(Value::as_array)
            .and_then(|s| s.first())
        {
            Some(first) => match first.get("start") {
                Some(start) if start.is_number() => start.as_u64()? + 1,
                _ => 1,
            },
            None => 1,
        };
        let absolute = crate::node_path::join(&[root, &relative]);
        if !seen.insert(format!("{absolute}:{line}:{column}")) {
            continue;
        }
        let text = text
            .strip_suffix('\n')
            .map(|t| t.strip_suffix('\r').unwrap_or(t))
            .unwrap_or(text);
        matches.push(ContentMatch {
            name: js::basename(&relative),
            absolute,
            relative,
            line,
            column,
            preview: preview_line(text)?,
        });
    }
    Some(matches)
}

/// `rankContentMatches` (search.ts): by the fuzzy score of `name preview`, high first, ties in
/// ripgrep's order.
fn rank_content(matches: Vec<ContentMatch>, query: &str, limit: usize) -> Vec<ContentMatch> {
    let query_lower = query.to_lowercase();
    let mut scored: Vec<(i64, ContentMatch)> = matches
        .into_iter()
        .map(|m| {
            let target = format!("{} {}", m.name, m.preview);
            (
                crate::fuzzy::score_fuzzy(&target, query, &query_lower, true).0,
                m,
            )
        })
        .collect();
    scored.sort_by_key(|m| std::cmp::Reverse(m.0));
    scored.into_iter().take(limit).map(|(_, m)| m).collect()
}

pub async fn search_content(ctx: Ctx, call: Call) -> Answer {
    let (Ok(include_hidden), Ok(include), Ok(exclude), Ok(limit)) = (
        optional_bool(&call, "includeHidden", true),
        optional_str(&call, "includePattern"),
        optional_str(&call, "excludePattern"),
        optional_number(&call, "limit"),
    ) else {
        return Answer::Original;
    };
    let (Some(workspace), Some(query)) = (
        optional(&call, "workspaceId")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::to_owned)),
        optional(&call, "query")
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::to_owned)),
    ) else {
        return Answer::Original;
    };
    let query = js::trim(&query).to_owned();
    if query.is_empty() {
        return Answer::Value(Output::json(json!({ "matches": [] })));
    }
    let Some(root) = workspace_root(&ctx, workspace)
        .await
        .and_then(|r| normalize_absolute(&r))
    else {
        return Answer::Original;
    };
    let args = ripgrep_args(
        &query,
        include_hidden,
        include.as_deref().unwrap_or(""),
        exclude.as_deref().unwrap_or(""),
    );
    let Some(stdout) = run_ripgrep(&root, args).await else {
        return Answer::Original;
    };
    let limit = safe_limit_f64(limit);
    let Some(matches) = parse_ripgrep(
        &stdout,
        &root,
        (limit * CANDIDATE_MULTIPLIER).ceil() as usize,
    ) else {
        return Answer::Original;
    };
    let matches: Vec<Value> = rank_content(matches, &query, limit.trunc() as usize)
        .into_iter()
        .map(|m| {
            json!({
                "absolutePath": m.absolute,
                "relativePath": m.relative,
                "line": m.line,
                "column": m.column,
                "preview": m.preview,
            })
        })
        .collect();
    Answer::Value(Output::json(json!({ "matches": matches })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_follow_search_ts() {
        let re = |g: &str| glob_to_regex(g).map(|r| r.as_str().to_owned());
        let any = r"[^\n\r\u{2028}\u{2029}]";
        assert_eq!(re("*.ts"), Some(format!(r"^(?:{any}*/)?[^/]*\.ts$")));
        assert_eq!(re("src/"), Some(format!("^src/{any}*$")));
        assert_eq!(
            re("./a/**/b?.rs"),
            Some(format!(
                r"^a/(?:{any}*/)?b[^/\u{{10000}}-\u{{10FFFF}}]\.rs$"
            ))
        );
        let filter = PathFilter::new("src/**,*.md", "!**/gen/**").unwrap();
        assert!(filter.matches("./src/a.ts") && filter.matches("docs/x.md"));
        assert!(!filter.matches("src/gen/a.ts") && !filter.matches("lib/a.ts"));
        assert_eq!(parse_globs(" a , !b ,, ! "), ["a", "b"]);
        assert_eq!(safe_limit(None), 20);
        assert_eq!(safe_limit(Some(2.7)), 2);
        assert_eq!(safe_limit(Some(-5.0)), 1);
        assert_eq!(safe_limit(Some(9999.0)), 500);
    }

    #[test]
    fn previews_cut_at_utf16_units() {
        assert_eq!(preview_line("  a\t").as_deref(), Some("a"));
        let long = "x".repeat(200);
        assert_eq!(preview_line(&long), Some(format!("{}...", "x".repeat(157))));
        let split = format!("{}\u{1F600}{}", "x".repeat(156), "y".repeat(10));
        assert_eq!(preview_line(&split), None);
        let whole = format!("{}\u{1F600}{}", "x".repeat(155), "y".repeat(10));
        assert_eq!(
            preview_line(&whole),
            Some(format!("{}\u{1F600}...", "x".repeat(155)))
        );
    }

    #[test]
    fn ripgrep_lines_parse_like_search_ts() {
        let out = concat!(
            r#"{"type":"begin","data":{"path":{"text":"./src/a.ts"}}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"text":"./src/a.ts"},"lines":{"text":"  let foo = 1;\r\n"},"line_number":3,"submatches":[{"match":{"text":"foo"},"start":6,"end":9}]}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"text":"./src/a.ts"},"lines":{"text":"  let foo = 1;\n"},"line_number":3,"submatches":[{"start":6,"end":9}]}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"bytes":"AA=="},"lines":{"text":"x"},"line_number":1,"submatches":[]}}"#,
            "\n",
            r#"{"type":"match","data":{"path":{"text":"b.md"},"lines":{"bytes":"AA=="},"line_number":null,"submatches":[]}}"#,
            "\n",
        );
        let matches = parse_ripgrep(out, "/r", 10).unwrap();
        let got: Vec<_> = matches
            .iter()
            .map(|m| {
                (
                    m.absolute.as_str(),
                    m.name.as_str(),
                    m.line.clone(),
                    m.column,
                    m.preview.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("/r/src/a.ts", "a.ts", json!(3), 7, "let foo = 1;"),
                ("/r/b.md", "b.md", json!(1), 1, "")
            ]
        );
        assert_eq!(parse_ripgrep(out, "/r", 1).unwrap().len(), 1);
    }
}
