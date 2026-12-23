//! What host-service gets from JavaScript and Node, rebuilt where Rust differs:
//! `Date#toISOString`, `localeCompare`, `path.basename`/`path.resolve`, and the path checks
//! in `runtime/path-state/path-state.ts`.

use std::cmp::Ordering;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};

/// `new Date(ms).toISOString()`: `YYYY-MM-DDTHH:mm:ss.sssZ`, or `±YYYYYY-...` outside 0..=9999.
pub fn iso_string(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let in_day = ms.rem_euclid(86_400_000);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year < 0 {
        format!("-{:06}", -year)
    } else {
        format!("+{year:06}")
    };
    format!(
        "{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        in_day / 3_600_000,
        in_day / 60_000 % 60,
        in_day / 1000 % 60,
        in_day % 1000
    )
}

/// `Date.parse` for the ISO strings the agent CLIs write: a date, or a date and time with `Z` or
/// an offset. shortcut: a time without an offset is local in JavaScript and answers None here, as
/// does every non-ISO form; nothing read so far writes one.
pub fn parse_iso(value: &str) -> Option<i64> {
    static ISO: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"^([0-9]{4})-([0-9]{2})-([0-9]{2})(?:T([0-9]{2}):([0-9]{2})(?::([0-9]{2})(?:\.([0-9]+))?)?(Z|[+-][0-9]{2}:[0-9]{2})?)?$",
        )
        .expect("valid")
    });
    let c = ISO.captures(value)?;
    let n = |i: usize| c.get(i).map_or(Some(0), |m| m.as_str().parse::<i64>().ok());
    let (year, month, day) = (n(1)?, n(2)?, n(3)?);
    let (hour, minute, second) = (n(4)?, n(5)?, n(6)?);
    if c.get(4).is_some() && c.get(8).is_none() {
        return None;
    }
    let ms = c.get(7).map_or(Some(0), |m| {
        format!("{:0<3}", &m.as_str()[..m.as_str().len().min(3)])
            .parse::<i64>()
            .ok()
    })?;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    if day < 1 || day > days_in_month || hour > 24 || minute > 59 || second > 59 {
        return None;
    }
    if hour == 24 && (minute, second, ms) != (0, 0, 0) {
        return None;
    }
    let offset = match c.get(8).map(|m| m.as_str()) {
        None | Some("Z") => 0,
        Some(o) => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            let (h, m) = (o[1..3].parse::<i64>().ok()?, o[4..6].parse::<i64>().ok()?);
            if h > 23 || m > 59 {
                return None;
            }
            sign * (h * 60 + m)
        }
    };
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + hour) * 60 + minute - offset) * 60_000 + second * 1000 + ms)
}

static COLLATOR: LazyLock<Option<CollatorBorrowed<'static>>> =
    LazyLock::new(|| Collator::try_new(Default::default(), CollatorOptions::default()).ok());

/// `a.localeCompare(b)` with no locale argument: ICU root collation, as Node runs it.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    match COLLATOR.as_ref() {
        Some(collator) => collator.compare(a, b),
        None => a.cmp(b),
    }
}

/// `path.basename` (posix): the last segment after trailing slashes are dropped, `.` and `..`
/// kept as they are; `""` for `/`.
pub fn basename(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// `path.resolve(base, path)` without touching the disk: `.` and `..` folded lexically.
pub fn resolve(base: &Path, path: &str) -> PathBuf {
    let joined = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        base.join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// JavaScript's WhiteSpace and LineTerminator characters, what `trim` and a regex's `\s` take;
/// not quite Rust's (`char::is_whitespace` also takes U+0085 and leaves U+FEFF).
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `String#trim`.
/// `value.slice(0, units)`: at most `units` UTF-16 units. shortcut: a pair the cut would split
/// is dropped whole, where JavaScript keeps its lone high half.
pub fn slice_utf16(value: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in value.char_indices() {
        used += c.len_utf16();
        if used > units {
            return &value[..i];
        }
    }
    value
}

#[test]
fn slice_utf16_counts_as_javascript_does() {
    assert_eq!(slice_utf16("ab😀c", 3), "ab");
    assert_eq!(slice_utf16("ab😀c", 4), "ab😀");
    assert_eq!(slice_utf16("abc", 9), "abc");
}

pub fn trim(value: &str) -> &str {
    value.trim_matches(is_space)
}

const ENOTDIR: i32 = 20;
const ELOOP: i32 = 62;
const ENAMETOOLONG: i32 = 63;
const EPERM: i32 = 1;
const EACCES: i32 = 13;

/// `isMissingPath` (path-state.ts): `Some(true)` when `stat` says the path cannot exist,
/// `Some(false)` when it exists or only refuses access, `None` for any other error, which
/// host-service throws.
pub fn is_missing_path(path: &Path) -> Option<bool> {
    missing(std::fs::metadata(path))
}

/// `isMissingPath(path, { followSymlinks: false })`: a dangling link is not missing.
pub fn is_missing_entry(path: &Path) -> Option<bool> {
    missing(std::fs::symlink_metadata(path))
}

fn missing(stat: std::io::Result<std::fs::Metadata>) -> Option<bool> {
    match stat {
        Ok(_) => Some(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(true),
        Err(error) => match error.raw_os_error() {
            Some(ENOTDIR | ELOOP | ENAMETOOLONG) => Some(true),
            Some(EPERM | EACCES) => Some(false),
            _ => None,
        },
    }
}

/// `isWorktreeRepositoryMissing` (path-state.ts): a linked worktree whose `.git` file points at
/// a git dir that is gone.
pub fn is_worktree_repository_missing(worktree: &Path) -> Option<bool> {
    static GITDIR: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r"(?mR)^gitdir:\s*(.+)$").ok());
    let Ok(pointer) = std::fs::read(worktree.join(".git")) else {
        return Some(false);
    };
    let pointer = String::from_utf8_lossy(&pointer);
    let Some(git_dir) = GITDIR
        .as_ref()?
        .captures(&pointer)
        .and_then(|c| c.get(1))
        .map(|m| trim(m.as_str()).to_owned())
        .filter(|g| !g.is_empty())
    else {
        return Some(false);
    };
    is_missing_path(&resolve(worktree, &git_dir))
}

/// Whether `key` is an array index, which a JavaScript object lists first: `0` to
/// `4294967294`, written without a sign or leading zeros.
pub fn is_array_index(key: &str) -> bool {
    (key == "0" || (!key.starts_with('0') && !key.is_empty()))
        && key.bytes().all(|b| b.is_ascii_digit())
        && key.parse::<u64>().is_ok_and(|n| n < 4_294_967_295)
}

/// The keys of `map` in a JavaScript object's own order: array indexes first, ascending, then
/// every other key in the order it arrived.
pub fn property_order(
    map: serde_json::Map<String, serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    let (mut indexes, others): (Vec<_>, Vec<_>) =
        map.into_iter().partition(|(k, _)| is_array_index(k));
    indexes.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or_default());
    indexes.into_iter().chain(others).collect()
}

/// `crypto.randomUUID()`: a version 4 UUID from the system's random source.
pub fn random_uuid() -> Option<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// `Number.prototype.toString()`: the shortest digits that read back as `x`, laid out as
/// ECMAScript's `Number::toString` lays them out (an exponent from 1e21 and below 1e-6).
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if x < 0.0 {
        return format!("-{}", number_to_string(-x));
    }
    // Rust's `{:e}` gives the same shortest round-trip digits.
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits = mantissa.replace('.', "");
    let k = digits.len() as i64;
    let n = exp.parse::<i64>().unwrap_or(0) + 1;
    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let sign = if e >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    }
}

/// `JSON.stringify(value)` for a value `JSON.parse` made: numbers as JavaScript writes them,
/// object keys in JavaScript's order.
pub fn stringify(value: &serde_json::Value) -> String {
    fn write(v: &serde_json::Value, out: &mut String) {
        use serde_json::Value;
        match v {
            Value::Number(n) => match n.as_f64().filter(|f| f.is_finite()) {
                Some(f) => out.push_str(&number_to_string(f)),
                None => out.push_str("null"),
            },
            Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(item, out);
                }
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                for (i, (key, item)) in property_order(map.clone()).iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push(':');
                    write(item, out);
                }
                out.push('}');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut out = String::new();
    write(value, &mut out);
    out
}

/// `JSON.stringify(value, null, 2)` for a value `JSON.parse` made: numbers as JavaScript
/// writes them, object keys in JavaScript's order.
pub fn stringify_pretty(value: &serde_json::Value) -> String {
    fn write(v: &serde_json::Value, level: usize, out: &mut String) {
        use serde_json::Value;
        let pad = |n: usize| "  ".repeat(n);
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => match n.as_f64().filter(|f| f.is_finite()) {
                Some(f) => out.push_str(&number_to_string(f)),
                None => out.push_str("null"),
            },
            Value::String(s) => out.push_str(&Value::String(s.clone()).to_string()),
            Value::Array(items) if items.is_empty() => out.push_str("[]"),
            Value::Array(items) => {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&pad(level + 1));
                    write(item, level + 1, out);
                }
                out.push('\n');
                out.push_str(&pad(level));
                out.push(']');
            }
            Value::Object(map) if map.is_empty() => out.push_str("{}"),
            Value::Object(map) => {
                out.push_str("{\n");
                for (i, (key, item)) in property_order(map.clone()).iter().enumerate() {
                    if i > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&pad(level + 1));
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push_str(": ");
                    write(item, level + 1, out);
                }
                out.push('\n');
                out.push_str(&pad(level));
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_string_matches_javascript() {
        assert_eq!(iso_string(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_string(1_789_000_009_123), "2026-09-10T00:26:49.123Z");
        assert_eq!(iso_string(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_string(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(
            iso_string(253_402_300_800_000),
            "+010000-01-01T00:00:00.000Z"
        );
    }

    #[test]
    /// Expected values printed by Node's `Date.parse`.
    fn parse_iso_matches_javascript() {
        for (value, ms) in [
            ("2026-09-10T00:26:49.123Z", Some(1_789_000_009_123)),
            ("2026-09-10T00:26:49.1234567Z", Some(1_789_000_009_123)),
            ("2026-09-10T00:26:49.1Z", Some(1_789_000_009_100)),
            ("2026-09-10T08:26:49+08:00", Some(1_789_000_009_000)),
            ("2000-02-29", Some(951_782_400_000)),
            ("1969-12-31T23:59:59.999Z", Some(-1)),
            ("2026-09-10T00:26Z", Some(1_788_999_960_000)),
            ("2001-02-29", None),
            ("2026-09-10T00:26:49", None),
            ("yesterday", None),
            ("2026-09-10T00:26:49.\u{661}\u{662}\u{663}Z", None),
            ("2026-09-10T00:26:49+0\u{661}:00", None),
        ] {
            assert_eq!(parse_iso(value), ms, "{value}");
        }
    }

    #[test]
    /// Expected values printed by Node (`localeCompare`) and Electron 44 run as Node.
    fn locale_compare_sorts_like_icu() {
        let mut tags = vec!["b", "a_1", "a1", "a-b", "a b", "B", "ä"];
        tags.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(tags, ["ä", "a b", "a_1", "a-b", "a1", "b", "B"]);
    }

    #[test]
    fn basename_and_resolve_follow_node() {
        assert_eq!(basename("/a/b/"), "b");
        assert_eq!(basename("/"), "");
        assert_eq!(basename("/a/b/."), ".");
        assert_eq!(basename("/a/b/.."), "..");
        assert_eq!(trim("\u{85}x\u{feff} "), "\u{85}x");
        assert_eq!(
            resolve(Path::new("/w/x"), "../r/.git/worktrees/x"),
            PathBuf::from("/w/r/.git/worktrees/x")
        );
        assert_eq!(
            resolve(Path::new("/w/x"), "/abs/./p"),
            PathBuf::from("/abs/p")
        );
    }

    #[test]
    fn worktree_repository_missing_reads_the_gitdir_pointer() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(is_worktree_repository_missing(dir.path()), Some(false));
        std::fs::write(
            dir.path().join(".git"),
            "gitdir: ../gone/.git/worktrees/x\n",
        )
        .expect("write");
        assert_eq!(is_worktree_repository_missing(dir.path()), Some(true));
        std::fs::write(
            dir.path().join(".git"),
            format!("gitdir:\n{}\n", dir.path().display()),
        )
        .expect("write");
        assert_eq!(is_worktree_repository_missing(dir.path()), Some(false));
        assert_eq!(is_missing_path(&dir.path().join("nope")), Some(true));
        assert_eq!(
            is_missing_path(&dir.path().join(".git/below-a-file")),
            Some(true)
        );
    }
}
