//! The write-free parts of `workspaces.create` (trpc/router/workspaces/workspaces.ts) and of
//! workspace-creation's helpers: branch names, the project's branch prefix, where the worktree
//! goes. The setup command is `config::initial_command`; the git and disk steps are in
//! `worktree`; `saga` runs the create itself (6-4e-4d).

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::js;
use crate::node_path;

/// `MAX_BRANCH_LENGTH` and `SUFFIX_RESERVE` (workspace-creation/utils/sanitize-branch.ts).
const DEDUPE_BASE_MAX: usize = 100 - 6;
/// `BRANCH_NAME_MAX` (workspace-creation/utils/ai-workspace-names.ts).
const CANDIDATE_MAX: usize = 25;
/// `DEFAULT_BRANCH_SEGMENT_MAX_LENGTH` (shared/workspace-launch/branch.ts).
const SEGMENT_MAX: usize = 50;

fn is_slug_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

/// `sanitizeBranchCandidate` (ai-workspace-names.ts): a typed name as a lowercase slug of at
/// most 25 characters.
pub(super) fn sanitize_branch_candidate(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let mut out = String::new();
    for c in js::trim(&lower).chars() {
        let c = if js::is_space(c) { '-' } else { c };
        // Dashes collapse after the strip, so a dash never lands next to another one.
        if (is_slug_char(c) || c == '-') && !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    let out = out.trim_matches('-');
    // ASCII only by now, so bytes are UTF-16 units.
    out[..out.len().min(CANDIDATE_MAX)]
        .trim_end_matches('-')
        .to_owned()
}

/// `TRAILING_INVALID_REF_CHARS` (branch.ts): `-`, `.` and `.lock` peeled off the end.
fn trim_trailing_ref_chars(mut s: &str) -> &str {
    loop {
        if let Some(rest) = s.strip_suffix(['-', '.']) {
            s = rest;
        } else if let Some(rest) = s.strip_suffix(".lock") {
            s = rest;
        } else {
            return s;
        }
    }
}

/// `sanitizeSegment(text, max, { preserveCase: true })` (branch.ts), the only form the prefix
/// takes. Its `@{` rule never fires: `{` is gone by then.
fn sanitize_segment_preserving_case(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in js::trim(text).chars() {
        let c = if js::is_space(c) { '-' } else { c };
        let allowed = c.is_ascii_alphanumeric() || "._+@-".contains(c);
        // `\.{2,}` then `-+`: neither collapse makes a run of the other, so one pass does both.
        let repeat = (c == '.' || c == '-') && out.ends_with(c);
        if allowed && !repeat {
            out.push(c);
        }
    }
    let out = out.trim_start_matches(['-', '.']);
    trim_trailing_ref_chars(&out[..out.len().min(max)]).to_owned()
}

/// A branch prefix setting: `branch_prefix_mode` and `branch_prefix_custom` of a project or
/// of `host_settings`.
#[derive(Clone, Copy, Default)]
pub(super) struct PrefixSetting<'a> {
    pub mode: Option<&'a str>,
    pub custom: Option<&'a str>,
}

/// `resolveProjectBranchPrefix`'s source: the project's setting when it has a mode, else the
/// host's (`None` when `host_settings` has no row). The caller reads git's `user.name` only for
/// `author` and `github`, and `gh`'s login only for `github`, as the original does.
pub(super) fn prefix_source<'a>(
    project: PrefixSetting<'a>,
    host: Option<PrefixSetting<'a>>,
) -> PrefixSetting<'a> {
    if project.mode.is_some() {
        project
    } else {
        host.unwrap_or_default()
    }
}

/// `resolveProjectBranchPrefix` (branch-prefix.ts) with `resolveBranchPrefix` (branch.ts), from
/// the values read: `author` is git's `user.name`, `github` the trimmed `gh` login (`None` when
/// blank or unreadable). `None` for no prefix, also when it names an existing branch.
pub(super) fn project_branch_prefix(
    source: PrefixSetting<'_>,
    author: Option<&str>,
    github: Option<&str>,
    existing: &[String],
) -> Option<String> {
    let prefix = match source.mode.unwrap_or("none") {
        "custom" => given(source.custom),
        "author" => given(author),
        "github" => given(github).or(given(author)),
        _ => None,
    }?;
    let prefix = sanitize_segment_preserving_case(prefix, SEGMENT_MAX);
    // git cannot hold both `team` and `team/x`.
    let lower = prefix.to_lowercase();
    let taken = existing.iter().any(|b| b.to_lowercase() == lower);
    (!prefix.is_empty() && !taken).then_some(prefix)
}

/// JavaScript's `value || null` for a string.
fn given(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

/// `Date.now().toString(36)`.
fn now_base36() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut n = ms;
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// `deduplicateBranchName` (workspace-creation/utils/sanitize-branch.ts, not the shared one):
/// `-2`, `-3`, ... until no branch has the name, ignoring case; the base is cut first so the
/// result stays within 100 characters.
pub(super) fn deduplicate_branch_name(candidate: &str, existing: &[String]) -> String {
    if candidate.is_empty() {
        return String::new();
    }
    let taken: HashSet<String> = existing.iter().map(|b| b.to_lowercase()).collect();
    if !taken.contains(&candidate.to_lowercase()) {
        return candidate.to_owned();
    }
    let units: usize = candidate.chars().map(char::len_utf16).sum();
    let base = if units <= DEDUPE_BASE_MAX {
        candidate.to_owned()
    } else {
        let cut = js::slice_utf16(candidate, DEDUPE_BASE_MAX);
        if cut.chars().map(char::len_utf16).sum::<usize>() < DEDUPE_BASE_MAX {
            // The cut split a pair: Node keeps its lone high half, which git and SQLite get as
            // U+FFFD, and `[-.]+$` cannot strip it.
            format!("{cut}\u{FFFD}")
        } else {
            cut.trim_end_matches(['-', '.']).to_owned()
        }
    };
    for suffix in 2..10_000 {
        let name = format!("{base}-{suffix}");
        if !taken.contains(&name.to_lowercase()) {
            return name;
        }
    }
    format!("{base}-{}", now_base36())
}

/// `FILLER_WORDS` (workspace-creation/utils/prompt-branch-slug.ts).
const FILLER_WORDS: &[&str] = &[
    "things",
    "thing",
    "stuff",
    "something",
    "really",
    "okay",
    "ok",
    "need",
    "make",
    "get",
    "does",
    "basically",
    "anything",
    "actually",
    "a",
    "about",
    "an",
    "and",
    "are",
    "at",
    "be",
    "can",
    "could",
    "do",
    "for",
    "hello",
    "help",
    "hey",
    "hi",
    "i",
    "im",
    "in",
    "into",
    "is",
    "it",
    "just",
    "let",
    "lets",
    "look",
    "me",
    "my",
    "of",
    "on",
    "or",
    "our",
    "please",
    "pls",
    "s",
    "so",
    "sup",
    "thanks",
    "that",
    "the",
    "there",
    "this",
    "to",
    "u",
    "us",
    "want",
    "we",
    "will",
    "with",
    "would",
    "yo",
    "you",
    "your",
];

/// JavaScript's `\s`, as a regex class body (`js::is_space`).
const JS_SPACE: &str =
    r"\t\n\x0B\x0C\r \xA0\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

fn regex(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

/// The prompt's regexes. JavaScript's `/i` without `/u` folds ASCII only, and its `\d` is
/// ASCII, so the classes spell both cases out instead of Rust's Unicode `(?i)` and `\d`.
struct Patterns {
    fence: Regex,
    link_target: Regex,
    apostrophe: Regex,
    spaces: Regex,
    not_words: Vec<Regex>,
    secret_label: Regex,
    work_item: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let not_words = [
        r"://",
        r"^[wW][wW][wW]\.",
        "@",
        r"\\",
        r"^[~.]*/",
        r"/.*/",
        r"/.*\.[a-zA-Z]+$",
        r"[a-zA-Z0-9]\.[a-zA-Z]",
        r"[0-9]\.[0-9]+\.[0-9]",
        "=",
        r"^[0-9]+[.)]$",
    ];
    Some(Patterns {
        // JavaScript's `.` stops at `\r`, U+2028 and U+2029 as well as `\n`.
        fence: regex(r"^ {0,3}(`{3,}|~{3,})([^\n\r\x{2028}\x{2029}]*)$")?,
        link_target: regex(r"\]\([^)]*\)")?,
        apostrophe: regex(r"(\p{L})['’](\p{L})")?,
        spaces: regex(&format!("[{JS_SPACE}]+"))?,
        not_words: not_words.iter().map(|p| regex(p)).collect::<Option<_>>()?,
        // Matched on the ASCII-lowercased label.
        secret_label: regex(
            r"^(?:(?:api[-_]?key|credential|key|passw(?:or)?d|pwd|secret|token)s?:?|pass:)$",
        )?,
        work_item: regex(r"[#!][0-9]+")?,
    })
});

/// `firstProseLine`: the first non-blank line outside fenced code.
fn first_prose_line<'a>(fence_re: &Regex, prompt: &'a str) -> &'a str {
    let mut fence = "";
    for line in prompt.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (run, rest) = fence_re.captures(line).map_or(("", ""), |c| {
            let group = |i| c.get(i).map_or("", |m| m.as_str());
            (group(1), group(2))
        });
        if !fence.is_empty() {
            let closes = run.chars().next() == fence.chars().next()
                && run.len() >= fence.len()
                && js::trim(rest).is_empty();
            if closes {
                fence = "";
            }
            continue;
        }
        if !run.is_empty() {
            fence = run;
            continue;
        }
        if !js::trim(line).is_empty() {
            return line;
        }
    }
    ""
}

fn is_work_item_label(token: &str, next: &str) -> bool {
    let next = next.as_bytes();
    ["issue", "pr", "mr"]
        .iter()
        .any(|l| token.eq_ignore_ascii_case(l))
        && matches!(next.first(), Some(b'#' | b'!'))
        && next.get(1).is_some_and(u8::is_ascii_digit)
}

fn follows_secret_label(p: &Patterns, tokens: &[&str], index: usize) -> bool {
    let at = |i: Option<usize>| i.and_then(|i| tokens.get(i)).copied().unwrap_or("");
    let previous = at(index.checked_sub(1));
    let linking = ["is", "was", "=", ":"]
        .iter()
        .any(|w| previous.eq_ignore_ascii_case(w));
    let label = if linking {
        at(index.checked_sub(2))
    } else {
        previous
    };
    if !p.secret_label.is_match(&label.to_ascii_lowercase()) {
        return false;
    }
    // "token refresh" names a task; "token Abc123" or "token: x" is a value.
    label.ends_with(':')
        || previous == "="
        || previous == ":"
        || tokens[index].chars().any(|c| !c.is_ascii_lowercase())
}

fn looks_like_id_or_secret(token: &str) -> bool {
    let bare: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
    let has_digit = bare.bytes().any(|b| b.is_ascii_digit());
    (bare.len() >= 16 && has_digit)
        || bare.len() >= 32
        || (bare.len() >= 7 && bare.bytes().all(|b| b.is_ascii_hexdigit()) && has_digit)
        || (bare.len() >= 6 && bare.bytes().all(|b| b.is_ascii_digit()))
}

/// `promptBranchSlug` (prompt-branch-slug.ts): up to four words of the prompt's first prose
/// line, at most 30 characters, for the first branch and folder name. `None` when nothing is
/// left: a greeting, only links, or a non-Latin script.
pub(super) fn prompt_branch_slug(prompt: &str) -> Option<String> {
    let p = PATTERNS.as_ref()?;
    let line = first_prose_line(&p.fence, prompt);
    let line = p.link_target.replace_all(line, "]");
    let line = p.apostrophe.replace_all(&line, "${1}${2}");
    let tokens: Vec<&str> = p.spaces.split(&line).collect();
    let kept: Vec<&str> = (0..tokens.len())
        .filter(|&i| {
            let token = tokens[i];
            !is_work_item_label(token, tokens.get(i + 1).copied().unwrap_or(""))
                && !follows_secret_label(p, &tokens, i)
                && !p.not_words.iter().any(|re| re.is_match(token))
                && !looks_like_id_or_secret(token)
        })
        .map(|i| tokens[i])
        .collect();
    let text = p.work_item.replace_all(&kept.join(" "), " ").to_lowercase();
    let mut transliterated = String::new();
    for c in text.chars() {
        match c {
            'ß' => transliterated.push_str("ss"),
            'æ' => transliterated.push_str("ae"),
            'ø' => transliterated.push('o'),
            'œ' => transliterated.push_str("oe"),
            'đ' => transliterated.push('d'),
            'ł' => transliterated.push('l'),
            'þ' => transliterated.push_str("th"),
            c => transliterated.push(c),
        }
    }
    let nfkd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd().normalize(&transliterated);
    let stripped: String = nfkd
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    let mut picked: Vec<&str> = Vec::new();
    let words = stripped
        .split(|c: char| !is_slug_char(c))
        .filter(|w| !w.is_empty() && !FILLER_WORDS.contains(w));
    for word in words {
        if picked.len() == 4 {
            break;
        }
        let length: usize = picked.iter().map(|w| w.len() + 1).sum::<usize>() + word.len();
        if length > 30 {
            break;
        }
        picked.push(word);
    }
    (!picked.is_empty()).then(|| picked.join("-"))
}

/// `derivePrLocalBranchName` (pr-branch-name.ts): the head ref for a same-repo PR, else
/// `<fork owner>/<head ref>`, else `pr/<number>`. `Err` is the original's thrown message.
#[allow(dead_code)] // The PR path (6-4e-4e) is its first caller.
pub(super) fn derive_pr_local_branch_name(
    number: Option<u64>,
    head_ref_name: &str,
    head_repository_owner: &str,
    is_cross_repository: bool,
) -> Result<String, &'static str> {
    let head_ref = js::trim(head_ref_name);
    if head_ref.is_empty() {
        return Err("derivePrLocalBranchName: headRefName is required");
    }
    if !is_cross_repository {
        return Ok(head_ref.to_owned());
    }
    let owner = js::trim(head_repository_owner).to_lowercase();
    if !owner.is_empty() {
        return Ok(format!("{owner}/{head_ref}"));
    }
    match number.filter(|n| *n != 0) {
        Some(n) => Ok(format!("pr/{n}")),
        None => Err("derivePrLocalBranchName: headRepositoryOwner is required for cross-repo PRs"),
    }
}

/// friendly-words 1.3.1's `predicates` and `objects` (MIT, Glitch), one per line.
static FRIENDLY_WORDS: LazyLock<(Vec<&str>, Vec<&str>)> = LazyLock::new(|| {
    (
        include_str!("workspace_create/friendly_predicates.txt")
            .lines()
            .collect(),
        include_str!("workspace_create/friendly_objects.txt")
            .lines()
            .collect(),
    )
});

/// A random index below `len`: std's per-process random hash keys stand in for
/// `Math.random`, which is no stronger.
fn random_below(len: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    let hash = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    (hash % len.max(1) as u64) as usize
}

/// `generateFriendlyBranchName` (shared/workspace-launch/friendly-branch-name.ts):
/// `<predicate>-<object>`, such as `cheerful-umbrella`.
pub(super) fn generate_friendly_branch_name() -> String {
    let (predicates, objects) = &*FRIENDLY_WORDS;
    format!(
        "{}-{}",
        predicates[random_below(predicates.len())],
        objects[random_below(objects.len())]
    )
}

/// `resolveProjectWorktreesFolder` (shared/worktree-paths.ts): the project's name as a folder,
/// with an id suffix when another project's name makes the same folder; its id when the name
/// makes none.
pub(super) fn project_worktrees_folder(
    project_id: &str,
    project_name: &str,
    other_names: &[String],
) -> String {
    let folder = super::workspace_cleanup::ops::folder_name(project_name);
    if folder.is_empty() {
        return project_id.to_owned();
    }
    let lower = folder.to_lowercase();
    let taken = other_names
        .iter()
        .any(|name| super::workspace_cleanup::ops::folder_name(name).to_lowercase() == lower);
    if taken {
        format!("{folder}-{}", js::slice_utf16(project_id, 8))
    } else {
        folder
    }
}

/// `getProjectWorktreesFolder` (workspace-creation/shared/local-project.ts): reads every other
/// project's name.
pub(super) fn get_project_worktrees_folder(
    conn: &rusqlite::Connection,
    project_id: &str,
    project_name: &str,
) -> rusqlite::Result<String> {
    let mut statement = conn.prepare("select name from projects where id <> ?1")?;
    let others = statement
        .query_map([project_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(project_worktrees_folder(project_id, project_name, &others))
}

/// `safeResolveWorktreePath` (shared/worktree-paths.ts): `<base>/<folder>/<branch>`, the base
/// being the project's or host's `worktreeBaseDir`, else `<app home>/worktrees`. `Err` is the
/// original's BAD_REQUEST message for a branch that leaves the project's folder. `None` when the
/// base is relative, which the original resolves against its own working folder.
pub(super) fn safe_resolve_worktree_path(
    folder: &str,
    branch: &str,
    base_dir: Option<&str>,
    app_home: &str,
) -> Option<Result<String, String>> {
    let base = base_dir.map_or_else(|| node_path::join(&[app_home, "worktrees"]), str::to_owned);
    let root = node_path::resolve(&[&base, folder])?;
    let path = node_path::resolve(&[&root, branch])?;
    if path != root && !path.starts_with(&format!("{root}/")) {
        return Some(Err(format!(
            "Invalid branch name: path traversal detected ({branch})"
        )));
    }
    Some(Ok(path))
}

pub(super) mod saga;
pub(super) mod worktree;

#[cfg(test)]
mod tests;
