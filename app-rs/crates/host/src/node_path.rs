//! Node's `path.posix` (`normalize`, `join`, `resolve`, `dirname`) and the `fs.Stats` numbers
//! host-service hands out, rebuilt byte for byte. `/` and `.` are single bytes in UTF-8, so
//! working on bytes gives what Node gives on UTF-16 code units.

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;

/// `normalizeString` from Node's `lib/path.js`.
fn normalize_string(path: &[u8], allow_above_root: bool) -> Vec<u8> {
    let mut res: Vec<u8> = Vec::new();
    let mut last_segment_length: usize = 0;
    let mut last_slash: isize = -1;
    let mut dots: i32 = 0;
    let mut code = 0u8;
    for i in 0..=path.len() {
        if i < path.len() {
            code = path[i];
        } else if code == b'/' {
            break;
        } else {
            code = b'/';
        }
        let i = i as isize;
        if code == b'/' {
            if last_slash == i - 1 || dots == 1 {
                // A run of slashes or a `.` segment: nothing to add.
            } else if dots == 2 {
                let ends_in_dot_dot = res.len() >= 2
                    && last_segment_length == 2
                    && res[res.len() - 1] == b'.'
                    && res[res.len() - 2] == b'.';
                if !ends_in_dot_dot {
                    if res.len() > 2 {
                        match res.iter().rposition(|&b| b == b'/') {
                            None => {
                                res.clear();
                                last_segment_length = 0;
                            }
                            Some(at) => {
                                res.truncate(at);
                                last_segment_length = match res.iter().rposition(|&b| b == b'/') {
                                    Some(p) => res.len() - 1 - p,
                                    None => res.len(),
                                };
                            }
                        }
                        last_slash = i;
                        dots = 0;
                        continue;
                    } else if !res.is_empty() {
                        res.clear();
                        last_segment_length = 0;
                        last_slash = i;
                        dots = 0;
                        continue;
                    }
                }
                if allow_above_root {
                    if res.is_empty() {
                        res.extend_from_slice(b"..");
                    } else {
                        res.extend_from_slice(b"/..");
                    }
                    last_segment_length = 2;
                }
            } else {
                let segment = &path[(last_slash + 1) as usize..i as usize];
                if !res.is_empty() {
                    res.push(b'/');
                }
                res.extend_from_slice(segment);
                last_segment_length = (i - last_slash - 1) as usize;
            }
            last_slash = i;
            dots = 0;
        } else if code == b'.' && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_default()
}

pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

/// `path.posix.normalize`.
pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let absolute = is_absolute(path);
    let trailing = path.ends_with('/');
    let mut out = normalize_string(path.as_bytes(), !absolute);
    if out.is_empty() {
        return if absolute {
            "/".into()
        } else if trailing {
            "./".into()
        } else {
            ".".into()
        };
    }
    if trailing {
        out.push(b'/');
    }
    let out = text(out);
    if absolute { format!("/{out}") } else { out }
}

/// `path.posix.join`.
pub fn join(parts: &[&str]) -> String {
    let joined = parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("/");
    if joined.is_empty() {
        return ".".into();
    }
    normalize(&joined)
}

/// `path.posix.resolve` for paths that reach an absolute one; `None` when Node would fall back
/// to the process's working directory, which is not this process's.
pub fn resolve(parts: &[&str]) -> Option<String> {
    let mut resolved = String::new();
    let mut absolute = false;
    for part in parts.iter().rev() {
        if part.is_empty() {
            continue;
        }
        resolved = format!("{part}/{resolved}");
        if is_absolute(part) {
            absolute = true;
            break;
        }
    }
    if !absolute {
        return None;
    }
    Some(format!(
        "/{}",
        text(normalize_string(resolved.as_bytes(), false))
    ))
}

/// `path.posix.dirname`.
pub fn dirname(path: &str) -> String {
    let bytes = path.as_bytes();
    if bytes.is_empty() {
        return ".".into();
    }
    let has_root = bytes[0] == b'/';
    let mut end: Option<usize> = None;
    let mut matched_slash = true;
    for i in (1..bytes.len()).rev() {
        if bytes[i] == b'/' {
            if !matched_slash {
                end = Some(i);
                break;
            }
        } else {
            matched_slash = false;
        }
    }
    match end {
        None => if has_root { "/" } else { "." }.into(),
        Some(1) if has_root => "//".into(),
        Some(end) => path[..end].to_owned(),
    }
}

/// `stats.mtimeMs` and friends: `sec * 1e3 + nsec / 1e6`, as a double.
fn ms(sec: i64, nsec: i64) -> f64 {
    sec as f64 * 1e3 + nsec as f64 / 1e6
}

pub fn mtime_ms(meta: &Metadata) -> f64 {
    ms(meta.mtime(), meta.mtime_nsec())
}

pub fn atime_ms(meta: &Metadata) -> f64 {
    ms(meta.atime(), meta.atime_nsec())
}

/// `stats.birthtimeMs`; on macOS from `st_birthtime`, as libuv reads it.
#[cfg(target_os = "macos")]
pub fn birthtime_ms(meta: &Metadata) -> Option<f64> {
    use std::os::macos::fs::MetadataExt as MacMetadataExt;
    Some(ms(meta.st_birthtime(), meta.st_birthtime_nsec()))
}

#[cfg(not(target_os = "macos"))]
pub fn birthtime_ms(_meta: &Metadata) -> Option<f64> {
    None
}

/// A JavaScript number as `String(n)` writes it, for the values stat gives (no exponents).
pub fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `stats.mtime.toISOString()`: Node builds the `Date` from the rounded milliseconds.
pub fn iso_of_ms(ms: f64) -> String {
    crate::js::iso_string((ms + 0.5).floor() as i64)
}

/// `${stats.mtimeMs}:${stats.size}` (workspace-fs `toRevision`).
pub fn revision(meta: &Metadata) -> String {
    format!("{}:{}", number(mtime_ms(meta)), meta.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected values printed by Electron 44 run as Node (`path.normalize`, `dirname`,
    /// `join("/h", c)`, `resolve("/r/s", c)`).
    #[test]
    fn matches_node_path() {
        let cases: [(&str, &str, &str, &str, &str); 9] = [
            ("/a/b/", "/a/b/", "/a", "/h/a/b/", "/a/b"),
            ("/a//b/../c/.", "/a/c", "/a//b/../c", "/h/a/c", "/a/c"),
            ("a/../..", "..", "a/..", "/", "/r"),
            ("/..", "/", "/", "/", "/"),
            ("//a", "/a", "//", "/h/a", "/a"),
            ("./x/", "x/", ".", "/h/x/", "/r/s/x"),
            ("", ".", ".", "/h", "/r/s"),
            ("/a/./b/..", "/a", "/a/./b", "/h/a", "/a"),
            ("a/b/../../..", "..", "a/b/../..", "/", "/r"),
        ];
        for (input, normalized, dir, joined, resolved) in cases {
            let normalize_input = if input.is_empty() { "." } else { input };
            assert_eq!(
                normalize(normalize_input),
                normalized,
                "normalize {input:?}"
            );
            assert_eq!(dirname(input), dir, "dirname {input:?}");
            assert_eq!(join(&["/h", input]), joined, "join {input:?}");
            assert_eq!(
                resolve(&["/r/s", input]).as_deref(),
                Some(resolved),
                "resolve {input:?}"
            );
        }
        assert_eq!(resolve(&["relative"]), None);
    }

    /// From a file Electron reported as mtimeMs 1795360985560.5903 (`stat -f %Fm`:
    /// 1795360985.560590347), mtime "2026-11-22T15:23:05.561Z", birthtimeMs 1795360985560.4736.
    #[test]
    fn matches_node_stat_numbers() {
        let m = ms(1_795_360_985, 560_590_347);
        assert_eq!(number(m), "1795360985560.5903");
        assert_eq!(iso_of_ms(m), "2026-11-22T15:23:05.561Z");
        assert_eq!(
            iso_of_ms(1_795_360_985_560.473_6),
            "2026-11-22T15:23:05.560Z"
        );
        assert_eq!(number(1_795_360_985_000.0), "1795360985000");
    }
}
