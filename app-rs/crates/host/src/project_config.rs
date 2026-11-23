//! The project config (`.organon/config.toml`, and v1's `config.json`) as host-service reads it:
//! TOML parsed as smol-toml 1.9.1 parses it (TOML 1.1), checked against the zod schema
//! (shared/project-config/schema.ts), resolved per environment (resolve.ts), and v1's JSON
//! files converted (v1.ts, host-service runtime/setup/config.ts).
//!
//! The parser follows smol-toml's code step by step, on UTF-16 units as JavaScript reads them,
//! so it accepts and refuses the same documents. A date or time value stops it early: no config
//! takes one, so a document with one is the original's to answer. Test vectors written by the
//! TypeScript: tests/project_config_vectors.json (scripts/project-config-vectors.ts).

use serde_json::{Map, Value, json};

use crate::js;

// ── TOML ─────────────────────────────────────────────────────────────

/// A TOML value as smol-toml hands it to JavaScript.
#[derive(Debug, Clone, PartialEq)]
pub enum Toml {
    Str(String),
    Bool(bool),
    Int(i64),
    Float(f64),
    Arr(Vec<Toml>),
    Tab(Tab),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Dotted,
    Explicit,
    Array,
    ArrayDotted,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Meta {
    kind: Kind,
    defined: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    key: String,
    value: Toml,
    /// smol-toml's table metadata: only for keys of headers and top-level key-values.
    meta: Option<Meta>,
    /// Inside an inline table: set as a value, so it cannot be extended or set again.
    assigned: bool,
}

/// A table, keys in the order they were defined.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tab {
    entries: Vec<Entry>,
}

impl Tab {
    fn find(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.key == key)
    }

    pub fn get(&self, key: &str) -> Option<&Toml> {
        self.find(key).map(|i| &self.entries[i].value)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.key.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Toml)> {
        self.entries.iter().map(|e| (e.key.as_str(), &e.value))
    }
}

/// Why a document was not parsed.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// smol-toml throws `TomlError`: the message, and where (in UTF-16 units).
    Toml { message: &'static str, ptr: usize },
    /// A date or time, valid or not: the original's to answer.
    Date,
    /// Values nested deeper than any config takes (`MAX_NESTING`): the original's to answer,
    /// so this parser never recurses far enough to run out of stack.
    TooDeep,
}

/// No valid config nests values more than a few levels (a list of commands in a table);
/// smol-toml itself stops at 1000.
const MAX_NESTING: i32 = 64;

type R<T> = Result<T, Fail>;

const LF: u16 = 0x0a;
const CR: u16 = 0x0d;
const TAB: u16 = 0x09;

fn fail<T>(message: &'static str, ptr: usize) -> R<T> {
    Err(Fail::Toml { message, ptr })
}

struct Parser<'a> {
    s: &'a [u16],
    p: usize,
    depth: i32,
}

#[derive(Clone)]
struct Step {
    key: String,
    element: Option<usize>,
}

fn is(c: Option<u16>, x: u8) -> bool {
    c == Some(u16::from(x))
}

fn is_digit(c: Option<u16>, base: u32) -> bool {
    let Some(c) = c else { return false };
    if base == 16 {
        (c > 0x2f && c < 0x3a) || (c > 0x40 && c < 0x47) || (c > 0x60 && c < 0x67)
    } else {
        c > 0x2f && u32::from(c) < 0x30 + base
    }
}

fn is_end(c: u16, delim: Option<u16>) -> bool {
    c == 0x20
        || c == TAB
        || c == LF
        || c == CR
        || delim.is_some_and(|d| c == d || c == 0x2c)
        || c == 0x23
}

fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn walk<'t>(mut t: &'t mut Tab, path: &[Step]) -> R<&'t mut Tab> {
    for step in path {
        let i = t.find(&step.key).ok_or(Fail::Date)?;
        t = match (&mut t.entries[i].value, step.element) {
            (Toml::Tab(child), None) => child,
            (Toml::Arr(items), Some(n)) => match items.get_mut(n) {
                Some(Toml::Tab(child)) => child,
                _ => return Err(Fail::Date),
            },
            _ => return Err(Fail::Date),
        };
    }
    Ok(t)
}

/// `peekTable`: `Ok(None)` is its `null` (a redefinition); the path of the table found, and for
/// a dotted key the key to set in it.
fn peek_table(
    root: &mut Tab,
    base: &[Step],
    key: &[String],
    kind: Kind,
) -> R<Option<(Vec<Step>, Option<String>)>> {
    let mut path: Vec<Step> = base.to_vec();
    let mut has_own = false;
    for (i, k) in key.iter().enumerate() {
        if i > 0 {
            let prev = &key[i - 1];
            let t = walk(root, &path)?;
            let at = t.find(prev).ok_or(Fail::Date)?;
            let state = t.entries[at].meta.ok_or(Fail::Date)?;
            if kind == Kind::Dotted && matches!(state.kind, Kind::Explicit | Kind::Array) {
                return Ok(None);
            }
            let element = match (&t.entries[at].value, state.kind) {
                (Toml::Arr(items), Kind::Array) => {
                    Some(items.len().checked_sub(1).ok_or(Fail::Date)?)
                }
                _ => None,
            };
            path.push(Step {
                key: prev.clone(),
                element,
            });
        }
        let t = walk(root, &path)?;
        has_own = t.find(k).is_some();
        if let Some(at) = t.find(k)
            && t.entries[at]
                .meta
                .is_some_and(|m| m.kind == Kind::Dotted && m.defined)
        {
            return Ok(None);
        }
        if !has_own {
            let created = if i < key.len() - 1 && kind == Kind::Array {
                Kind::ArrayDotted
            } else {
                kind
            };
            t.entries.push(Entry {
                key: k.clone(),
                value: Toml::Tab(Tab::default()),
                meta: Some(Meta {
                    kind: created,
                    defined: false,
                }),
                assigned: false,
            });
        }
    }
    let k = key.last().ok_or(Fail::Date)?;
    let t = walk(root, &path)?;
    let at = t.find(k).ok_or(Fail::Date)?;
    let entry = &mut t.entries[at];
    let state = entry.meta.as_mut().ok_or(Fail::Date)?;
    if state.kind != kind && !(kind == Kind::Explicit && state.kind == Kind::ArrayDotted) {
        return Ok(None);
    }
    if kind == Kind::Array {
        if !state.defined {
            state.defined = true;
            entry.value = Toml::Arr(Vec::new());
        }
        let Toml::Arr(items) = &mut entry.value else {
            return Err(Fail::Date);
        };
        items.push(Toml::Tab(Tab::default()));
        path.push(Step {
            key: k.clone(),
            element: Some(items.len() - 1),
        });
        return Ok(Some((path, None)));
    }
    if state.defined {
        return Ok(None);
    }
    state.defined = true;
    match kind {
        Kind::Explicit => {
            path.push(Step {
                key: k.clone(),
                element: None,
            });
            Ok(Some((path, None)))
        }
        _ if has_own => Ok(None),
        _ => Ok(Some((path, Some(k.clone())))),
    }
}

impl Parser<'_> {
    fn at(&self, i: usize) -> Option<u16> {
        self.s.get(i).copied()
    }

    fn skip_comment(&mut self) -> R<()> {
        while self.p < self.s.len() {
            let c = self.s[self.p];
            if c == LF {
                break;
            }
            if c == CR && self.at(self.p + 1) == Some(LF) {
                self.p += 1;
                break;
            }
            if (c < 0x20 && c != TAB) || c == 0x7f {
                return fail("control characters are not allowed in comments", self.p);
            }
            self.p += 1;
        }
        Ok(())
    }

    fn skip_void(&mut self, ban_new_lines: bool, ban_comments: bool) -> R<()> {
        let mut c: Option<u16> = None;
        while self.p < self.s.len() {
            while self.p < self.s.len() {
                let x = self.s[self.p];
                c = Some(x);
                let blank = x == 0x20
                    || x == TAB
                    || (!ban_new_lines
                        && (x == LF || (x == CR && self.at(self.p + 1) == Some(LF))));
                if !blank {
                    break;
                }
                self.p += 1;
            }
            if ban_comments || !is(c, b'#') {
                break;
            }
            self.skip_comment()?;
        }
        Ok(())
    }

    fn parse_key(&mut self, end: u8) -> R<Vec<String>> {
        let start = self.p;
        let mut state = 0;
        let mut parsed = Vec::new();
        let mut slice = 0;
        let mut c = self.at(self.p);
        loop {
            if is(c, end) {
                if state == 0 {
                    return fail("unexpected end of key", self.p);
                }
                if state == 1 {
                    parsed.push(text(&self.s[slice..self.p]));
                }
                self.p += 1;
                return Ok(parsed);
            } else if is(c, b'.') {
                if state == 0 {
                    return fail("illegal empty bare key", self.p);
                }
                if state == 1 {
                    parsed.push(text(&self.s[slice..self.p]));
                }
                state = 0;
            } else if state == 0 && (is(c, b'"') || is(c, b'\'')) {
                if c == self.at(self.p + 1) && c == self.at(self.p + 2) {
                    return fail(
                        "illegal quoted key: multiline strings are not allowed",
                        self.p,
                    );
                }
                parsed.push(self.parse_string()?);
                state = 2;
                self.p -= 1;
            } else if is(c, b' ') || is(c, b'\t') {
                if state == 1 {
                    parsed.push(text(&self.s[slice..self.p]));
                    state = 2;
                }
            } else if let Some(x) = c
                && (state == 2
                    || (x < 0x30 && x != 0x2d)
                    || (x > 0x39 && x < 0x41)
                    || (x > 0x5a && x < 0x61 && x != 0x5f)
                    || x > 0x7a)
            {
                return fail("illegal character in key", self.p);
            } else if state == 0 {
                state = 1;
                slice = self.p;
            }
            self.p += 1;
            c = self.at(self.p);
            if c.is_none_or(|x| x == 0) {
                break;
            }
        }
        fail("incomplete key-value: cannot find end of key", start)
    }

    fn parse_string(&mut self) -> R<String> {
        let start = self.p;
        let first = self.at(self.p);
        self.p += 1;
        let literal = is(first, b'\'');
        let multiline = first == self.at(self.p) && first == self.at(self.p + 1);
        if multiline {
            self.p += 2;
            let c = self.at(self.p);
            if c == Some(LF) {
                self.p += 1;
            } else if c == Some(CR) && self.at(self.p + 1) == Some(LF) {
                self.p += 2;
            }
        }
        let mut parsed: Vec<u16> = Vec::new();
        let mut slice = self.p;
        let mut state = 0;
        while self.p < self.s.len() {
            let c = self.s[self.p];
            if multiline && (c == LF || (c == CR && self.at(self.p + 1) == Some(LF))) {
                if state != 0 {
                    state = 3;
                }
            } else if (c < 0x20 && c != TAB) || c == 0x7f {
                return fail("control characters are not allowed in strings", self.p);
            } else if (state == 0 || state == 3)
                && Some(c) == first
                && (!multiline || (self.at(self.p + 1) == first && self.at(self.p + 2) == first))
            {
                if multiline {
                    if self.at(self.p + 3) == first {
                        self.p += 1;
                    }
                    if self.at(self.p + 3) == first {
                        self.p += 1;
                    }
                }
                if state == 0 {
                    parsed.extend_from_slice(&self.s[slice..self.p]);
                }
                self.p += if multiline { 3 } else { 1 };
                return String::from_utf16(&parsed).map_err(|_| Fail::Date);
            } else if state == 0 {
                if !literal && c == 0x5c {
                    parsed.extend_from_slice(&self.s[slice..self.p]);
                    slice = self.p;
                    state = 1;
                }
            } else if state == 1 {
                if c == 0x78 || c == 0x75 || c == 0x55 {
                    let err_ptr = self.p - 1;
                    self.p += 1;
                    let mut value: i32 = 0;
                    let len = match c {
                        0x78 => 2,
                        0x75 => 4,
                        _ => 8,
                    };
                    for _ in 0..len {
                        let digit = match self.at(self.p) {
                            Some(h @ 0x30..=0x39) => i32::from(h - 0x30),
                            Some(h @ 0x41..=0x46) => i32::from(h - 0x41 + 10),
                            Some(h @ 0x61..=0x66) => i32::from(h - 0x61 + 10),
                            _ => -1,
                        };
                        if digit < 0 {
                            return fail("invalid non-hex character in unicode escape", self.p);
                        }
                        // JavaScript's `(value << 4) | digit` works on 32-bit integers.
                        value = value.wrapping_shl(4) | digit;
                        self.p += 1;
                    }
                    if !(0..=0x10ffff).contains(&value) || (0xd800..=0xdfff).contains(&value) {
                        return fail("invalid unicode escape", err_ptr);
                    }
                    let ch = char::from_u32(value as u32).ok_or(Fail::Date)?;
                    let mut buf = [0u16; 2];
                    parsed.extend_from_slice(ch.encode_utf16(&mut buf));
                    slice = self.p;
                    self.p -= 1;
                    state = 0;
                } else if multiline && (c == 0x20 || c == TAB) {
                    state = 2;
                } else {
                    let escaped = match c {
                        0x62 => 0x08,
                        0x74 => TAB,
                        0x6e => LF,
                        0x66 => 0x0c,
                        0x72 => CR,
                        0x65 => 0x1b,
                        0x22 => 0x22,
                        0x5c => 0x5c,
                        _ => return fail("unrecognised escape sequence", self.p),
                    };
                    parsed.push(escaped);
                    slice = self.p + 1;
                    state = 0;
                }
            } else if c != 0x20 && c != TAB {
                if state == 2 {
                    return fail(
                        "invalid escape: only line-ending whitespace may be escaped",
                        slice,
                    );
                }
                state = if !literal && c == 0x5c { 1 } else { 0 };
                slice = self.p;
            }
            self.p += 1;
        }
        fail("unfinished string", start)
    }

    fn extract_value(&mut self, end: Option<u16>) -> R<Toml> {
        let err_ptr = self.p;
        let c = self.at(self.p);
        if is(c, b'[') || is(c, b'{') {
            if self.depth == 0 {
                return fail(
                    "document contains excessively nested structures. aborting.",
                    self.p,
                );
            }
            if self.depth <= 1000 - MAX_NESTING {
                return Err(Fail::TooDeep);
            }
            self.depth -= 1;
            let value = if is(c, b'[') {
                self.parse_array()?
            } else {
                Toml::Tab(self.parse_inline_table()?)
            };
            self.depth += 1;
            return Ok(value);
        }
        if is(c, b'"') || is(c, b'\'') {
            return self.parse_string().map(Toml::Str);
        }
        if is(c, b't') {
            for x in *b"rue" {
                self.p += 1;
                if !is(self.at(self.p), x) {
                    return fail("invalid value", err_ptr);
                }
            }
            self.p += 1;
            return Ok(Toml::Bool(true));
        }
        if is(c, b'f') {
            for x in *b"alse" {
                self.p += 1;
                if !is(self.at(self.p), x) {
                    return fail("invalid value", err_ptr);
                }
            }
            self.p += 1;
            return Ok(Toml::Bool(false));
        }
        if is(c, b'+') || is(c, b'-') {
            let start = self.p;
            let sign = if is(c, b'+') { 1 } else { -1 };
            self.p += 1;
            let next = self.at(self.p);
            return self.parse_number(start, next, sign, end);
        }
        if is(self.at(self.p + 4), b'-') && is(self.at(self.p + 7), b'-') {
            return self.parse_date(c, end);
        }
        if is(self.at(self.p + 2), b':') {
            return self.parse_time(c, end);
        }
        self.parse_number(self.p, c, 0, end)
    }

    fn parse_number(
        &mut self,
        start: usize,
        start_chr: Option<u16>,
        sign: i64,
        end: Option<u16>,
    ) -> R<Toml> {
        let mut c = start_chr;
        let mut state: i32 = 0;
        let mut underscores = false;
        if is(c, b'i') {
            for x in *b"nf" {
                self.p += 1;
                if !is(self.at(self.p), x) {
                    return fail("invalid value", start);
                }
            }
            self.p += 1;
            return Ok(Toml::Float(if sign < 0 {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            }));
        }
        if is(c, b'n') {
            for x in *b"an" {
                self.p += 1;
                if !is(self.at(self.p), x) {
                    return fail("invalid value", start);
                }
            }
            self.p += 1;
            return Ok(Toml::Float(f64::NAN));
        }
        if is(c, b'0') {
            self.p += 1;
            if self.p >= self.s.len() {
                return Ok(Toml::Int(0));
            }
            c = self.at(self.p);
            if c.is_some_and(|x| is_end(x, end)) {
                return Ok(Toml::Int(0));
            }
            if sign == 0 {
                if is(c, b'x') {
                    return self.parse_integer_base_n(start, 16, end);
                } else if is(c, b'b') {
                    return self.parse_integer_base_n(start, 2, end);
                } else if is(c, b'o') {
                    return self.parse_integer_base_n(start, 8, end);
                }
            }
            if is(c, b'.') {
                state = 2;
            } else if is(c, b'e') || is(c, b'E') {
                state = 4;
            } else {
                return fail("illegal leading zero", start);
            }
        } else if !is_digit(c, 10) {
            return fail("invalid value", start);
        }
        loop {
            self.p += 1;
            if self.p >= self.s.len() {
                break;
            }
            let x = self.s[self.p];
            if is_end(x, end) {
                break;
            }
            c = Some(x);
            if state == 0 {
                state = 1;
            }
            if x == 0x5f {
                if state & 1 == 0 {
                    return fail("illegal underscore", self.p);
                }
                state += 11;
                underscores = true;
            } else if state == 1 && x == 0x2e {
                state = 2;
            } else if (state == 1 || state == 3) && (x == 0x65 || x == 0x45) {
                state = 4;
            } else if state == 4 && (x == 0x2b || x == 0x2d) {
                state = 6;
            } else if !is_digit(c, 10) {
                return fail("illegal character in numeric literal", self.p);
            } else if state > 9 {
                state -= 11;
            } else if state & 1 == 0 {
                state += 1;
            }
        }
        if state == 0 {
            let digit = i64::from(start_chr.unwrap_or(0x30)) - 0x30;
            return Ok(Toml::Int(digit * if sign == 0 { 1 } else { sign }));
        }
        if state & 1 == 0 {
            return fail("unfinished numeric value", start);
        }
        let mut digits = text(&self.s[start..self.p]);
        if underscores {
            digits = digits.replace('_', "");
        }
        if state > 1 {
            // Checked above: a TOML float, which `parseFloat` and Rust read alike.
            return digits
                .parse::<f64>()
                .map(Toml::Float)
                .map_err(|_| Fail::Date);
        }
        self.parse_integer(&digits, 10, start)
    }

    fn parse_integer_base_n(&mut self, start: usize, base: u32, end: Option<u16>) -> R<Toml> {
        let mut underscore = 1;
        loop {
            self.p += 1;
            if self.p >= self.s.len() {
                break;
            }
            let x = self.s[self.p];
            if is_end(x, end) {
                break;
            }
            if x == 0x5f {
                if underscore & 1 == 1 {
                    return fail("illegal underscore", self.p);
                }
                underscore = 3;
            } else if !is_digit(Some(x), base) {
                return fail("illegal character in numeric literal", self.p);
            } else if underscore & 1 == 1 {
                underscore -= 1;
            }
        }
        if underscore & 1 == 1 {
            return fail("unfinished numeric value", self.p);
        }
        let mut digits = text(&self.s[start + 2..self.p]);
        if underscore != 0 {
            digits = digits.replace('_', "");
        }
        self.parse_integer(&digits, base, start)
    }

    fn parse_integer(&self, digits: &str, base: u32, start: usize) -> R<Toml> {
        const SAFE: i64 = (1 << 53) - 1;
        match i64::from_str_radix(digits, base) {
            Ok(v) if v.unsigned_abs() <= SAFE.unsigned_abs() => Ok(Toml::Int(v)),
            _ => fail("integer value cannot be represented losslessly", start),
        }
    }

    fn parse_date(&mut self, c: Option<u16>, end: Option<u16>) -> R<Toml> {
        let start = self.p;
        let digits = is_digit(c, 10) && (1..4).all(|i| is_digit(self.at(start + i), 10));
        if !digits {
            self.p = start;
            return self.parse_number(start, c, 0, end);
        }
        Err(Fail::Date)
    }

    fn parse_time(&mut self, c: Option<u16>, end: Option<u16>) -> R<Toml> {
        if !is_digit(c, 10) {
            // smol-toml steps back one unit here, so the error points before the value.
            let start = self.p.saturating_sub(1);
            self.p = start;
            return self.parse_number(start, c, 0, end);
        }
        if !is_digit(self.at(self.p + 1), 10) {
            return self.parse_number(self.p, c, 0, end);
        }
        Err(Fail::Date)
    }

    fn parse_array(&mut self) -> R<Toml> {
        let start = self.p;
        self.p += 1;
        let mut items = Vec::new();
        while self.p < self.s.len() {
            self.skip_void(false, false)?;
            if is(self.at(self.p), b']') {
                self.p += 1;
                return Ok(Toml::Arr(items));
            }
            items.push(self.extract_value(Some(0x5d))?);
            self.skip_void(false, false)?;
            let c = self.at(self.p);
            self.p += 1;
            if is(c, b']') {
                return Ok(Toml::Arr(items));
            }
            if !is(c, b',') {
                return fail("expected comma or end of structure", self.p - 1);
            }
        }
        fail("unfinished array", start)
    }

    fn parse_inline_table(&mut self) -> R<Tab> {
        let start = self.p;
        self.p += 1;
        let mut res = Tab::default();
        while self.p < self.s.len() {
            self.skip_void(false, false)?;
            if is(self.at(self.p), b'}') {
                self.p += 1;
                return Ok(res);
            }
            let err_ptr = self.p;
            let key = self.parse_key(b'=')?;
            let mut t = &mut res;
            for (i, k) in key.iter().enumerate() {
                if i > 0 {
                    let prev = &key[i - 1];
                    let at = match t.find(prev) {
                        Some(at) => at,
                        None => {
                            t.entries.push(Entry {
                                key: prev.clone(),
                                value: Toml::Tab(Tab::default()),
                                meta: None,
                                assigned: false,
                            });
                            t.entries.len() - 1
                        }
                    };
                    t = match &mut t.entries[at].value {
                        Toml::Tab(child) => child,
                        _ => return Err(Fail::Date),
                    };
                }
                if t.find(k).is_some_and(|at| t.entries[at].assigned) {
                    return fail("trying to redefine an already defined value", err_ptr);
                }
            }
            let k = key.last().ok_or(Fail::Date)?;
            if t.find(k).is_some() {
                return fail("trying to redefine an already defined value", err_ptr);
            }
            self.skip_void(true, true)?;
            let value = self.extract_value(Some(0x7d))?;
            t.entries.push(Entry {
                key: k.clone(),
                value,
                meta: None,
                assigned: true,
            });
            self.skip_void(false, false)?;
            let c = self.at(self.p);
            self.p += 1;
            if is(c, b'}') {
                return Ok(res);
            }
            if !is(c, b',') {
                return fail("expected comma or end of structure", self.p - 1);
            }
        }
        fail("unfinished table", start)
    }
}

/// `parse` from smol-toml with its default options.
pub fn parse_toml(source: &str) -> R<Tab> {
    let units: Vec<u16> = source.encode_utf16().collect();
    let mut ctx = Parser {
        s: &units,
        p: 0,
        depth: 1000,
    };
    let mut root = Tab::default();
    let mut current: Vec<Step> = Vec::new();
    if ctx.at(0) == Some(0xfeff) {
        ctx.p += 1;
    }
    ctx.skip_void(false, false)?;
    while ctx.p < ctx.s.len() {
        if is(ctx.at(ctx.p), b'[') {
            ctx.p += 1;
            let array = is(ctx.at(ctx.p), b'[');
            if array {
                ctx.p += 1;
            }
            let tmp = ctx.p;
            let key = ctx.parse_key(b']')?;
            if array {
                if !is(ctx.at(ctx.p), b']') {
                    return fail("expected end of table array declaration", ctx.p);
                }
                ctx.p += 1;
            }
            let kind = if array { Kind::Array } else { Kind::Explicit };
            match peek_table(&mut root, &[], &key, kind)? {
                Some((path, _)) => current = path,
                None => {
                    return fail("trying to redefine an already defined table or value", tmp);
                }
            }
        } else {
            let tmp = ctx.p;
            let key = ctx.parse_key(b'=')?;
            let Some((path, Some(k))) = peek_table(&mut root, &current, &key, Kind::Dotted)? else {
                return fail("trying to redefine an already defined table or value", tmp);
            };
            ctx.skip_void(true, true)?;
            let value = ctx.extract_value(None)?;
            let t = walk(&mut root, &path)?;
            let at = t.find(&k).ok_or(Fail::Date)?;
            t.entries[at].value = value;
        }
        ctx.skip_void(true, false)?;
        if ctx.p < ctx.s.len() {
            let c = ctx.s[ctx.p];
            if c != LF && (c != CR || ctx.at(ctx.p + 1) != Some(LF)) {
                return fail(
                    "each key-value declaration must be followed by an end-of-line",
                    ctx.p,
                );
            }
        }
        ctx.skip_void(false, false)?;
    }
    Ok(root)
}

/// `TomlError`'s line and column for a pointer, as `getLineColFromPtr` counts them: lines split
/// on `\r?\n`, the column in UTF-16 units after the last one.
pub fn line_column(source: &str, ptr: usize) -> (usize, usize) {
    let units: Vec<u16> = source.encode_utf16().take(ptr).collect();
    let before = String::from_utf16_lossy(&units);
    let lines = before.matches('\n').count() + 1;
    let tail = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .encode_utf16()
        .count();
    (lines, tail + 1)
}

// ── The schema ───────────────────────────────────────────────────────

/// `commandSchema`: a string or a list of strings.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields {
    pub run: Option<Command>,
    pub cwd: Option<String>,
    pub default: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub fields: Fields,
    pub cloud: Option<Fields>,
    pub local: Option<Fields>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub default: Option<f64>,
    pub label: Option<String>,
    pub preview: Option<bool>,
}

/// `ProjectConfig`, as zod returns it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectConfig {
    pub install: Option<Table>,
    pub setup: Option<Table>,
    pub archive: Option<Table>,
    pub terminals: Option<Vec<(String, Table)>>,
    pub ports: Option<Vec<(String, Port)>>,
}

/// `MAX_PREVIEW_PORTS`.
const MAX_PREVIEW_PORTS: usize = 13;

fn strict<'a>(t: &'a Tab, allowed: &[&str]) -> Option<&'a Tab> {
    t.keys().all(|k| allowed.contains(&k)).then_some(t)
}

fn command(v: &Toml) -> Option<Command> {
    match v {
        Toml::Str(s) => Some(Command::One(s.clone())),
        Toml::Arr(items) => items
            .iter()
            .map(|i| match i {
                Toml::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(Command::Many),
        _ => None,
    }
}

/// `z.string().trim().min(1)`.
fn cwd(v: &Toml) -> Option<String> {
    match v {
        Toml::Str(s) => Some(js::trim(s).to_owned()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn fields(t: &Tab, terminal: bool) -> Option<Fields> {
    let mut out = Fields::default();
    for (k, v) in t.iter() {
        match k {
            "run" => out.run = Some(command(v)?),
            "cwd" => out.cwd = Some(cwd(v)?),
            "default" if terminal => match v {
                Toml::Bool(b) => out.default = Some(*b),
                _ => return None,
            },
            "cloud" | "local" => {}
            _ => return None,
        }
    }
    Some(out)
}

fn table(v: &Toml, terminal: bool) -> Option<Table> {
    let Toml::Tab(t) = v else { return None };
    let own: &[&str] = if terminal {
        &["run", "default", "cwd", "cloud", "local"]
    } else {
        &["run", "cwd", "cloud", "local"]
    };
    let over: &[&str] = if terminal {
        &["run", "default", "cwd"]
    } else {
        &["run", "cwd"]
    };
    let t = strict(t, own)?;
    let env = |name: &str| -> Option<Option<Fields>> {
        match t.get(name) {
            None => Some(None),
            Some(Toml::Tab(o)) => fields(strict(o, over)?, terminal).map(Some),
            Some(_) => None,
        }
    };
    Some(Table {
        fields: fields(t, terminal)?,
        cloud: env("cloud")?,
        local: env("local")?,
    })
}

/// `CONFIG_NAME_PATTERN`: `^[a-z][a-z0-9_]*$`.
fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn port(v: &Toml) -> Option<Port> {
    let Toml::Tab(t) = v else { return None };
    let t = strict(t, &["default", "label", "preview"])?;
    let default = match t.get("default")? {
        Toml::Int(i) => *i as f64,
        Toml::Float(f) => *f,
        _ => return None,
    };
    if default.fract() != 0.0 || !(1.0..=65535.0).contains(&default) {
        return None;
    }
    let label = match t.get("label") {
        None => None,
        Some(Toml::Str(s)) => Some(s.clone()),
        Some(_) => return None,
    };
    let preview = match t.get("preview") {
        None => None,
        Some(Toml::Bool(b)) => Some(*b),
        Some(_) => return None,
    };
    Some(Port {
        default: Some(default),
        label,
        preview,
    })
}

fn named<T>(v: &Toml, item: impl Fn(&Toml) -> Option<T>) -> Option<Vec<(String, T)>> {
    let Toml::Tab(t) = v else { return None };
    t.iter()
        .map(|(k, v)| {
            is_name(k)
                .then(|| item(v).map(|x| (k.to_owned(), x)))
                .flatten()
        })
        .collect()
}

/// A `__proto__` key anywhere: zod treats it its own way (a record skips it, a strict object
/// reports it), so such a document is the original's to answer.
fn has_proto_key(t: &Tab) -> bool {
    t.iter().any(|(k, v)| {
        k == "__proto__"
            || match v {
                Toml::Tab(child) => has_proto_key(child),
                Toml::Arr(items) => items
                    .iter()
                    .any(|i| matches!(i, Toml::Tab(c) if has_proto_key(c))),
                _ => false,
            }
    })
}

/// `projectConfigSchema.safeParse`: `None` for any issue (the original then gives its messages).
pub fn validate(doc: &Tab) -> Option<ProjectConfig> {
    if has_proto_key(doc) {
        return None;
    }
    let doc = strict(doc, &["install", "setup", "archive", "terminals", "ports"])?;
    let phase = |name: &str| -> Option<Option<Table>> {
        doc.get(name)
            .map_or(Some(None), |v| table(v, false).map(Some))
    };
    let config = ProjectConfig {
        install: phase("install")?,
        setup: phase("setup")?,
        archive: phase("archive")?,
        terminals: match doc.get("terminals") {
            None => None,
            Some(v) => Some(named(v, |t| table(t, true))?),
        },
        ports: match doc.get("ports") {
            None => None,
            Some(v) => Some(named(v, port)?),
        },
    };
    let previews = config
        .ports
        .iter()
        .flatten()
        .filter(|(_, p)| p.preview == Some(true))
        .count();
    (previews <= MAX_PREVIEW_PORTS).then_some(config)
}

/// `parseProjectConfig`, accepting or not: `None` when the original's answer is an error list
/// or anything Rust does not reproduce (dates).
pub fn parse_project_config(source: &str) -> Option<ProjectConfig> {
    validate(&parse_toml(source).ok()?)
}

// ── Resolving ────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Phase {
    pub commands: Vec<String>,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Terminal {
    pub name: String,
    pub commands: Vec<String>,
    pub default: bool,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPort {
    pub name: String,
    pub default: f64,
    pub label: String,
    pub preview: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub install: Phase,
    pub setup: Phase,
    pub archive: Phase,
    pub terminals: Vec<Terminal>,
    pub ports: Vec<ResolvedPort>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Environment {
    Local,
    Cloud,
}

/// `toCommands`: blank commands dropped.
fn to_commands(run: Option<&Command>) -> Vec<String> {
    let all = match run {
        None => return Vec::new(),
        Some(Command::One(s)) => vec![s.clone()],
        Some(Command::Many(list)) => list.clone(),
    };
    all.into_iter()
        .filter(|c| !js::trim(c).is_empty())
        .collect()
}

/// `fieldsIn`: the table's own fields, then its environment's.
fn fields_in(table: Option<&Table>, env: Environment) -> Option<Fields> {
    let table = table?;
    let over = match env {
        Environment::Cloud => table.cloud.as_ref(),
        Environment::Local => table.local.as_ref(),
    };
    let mut f = table.fields.clone();
    if let Some(o) = over {
        merge(&mut f, o);
    }
    Some(f)
}

/// `Object.assign`: a field a later layer sets replaces the earlier one.
fn merge(into: &mut Fields, from: &Fields) {
    if from.run.is_some() {
        into.run.clone_from(&from.run);
    }
    if from.cwd.is_some() {
        into.cwd.clone_from(&from.cwd);
    }
    if from.default.is_some() {
        into.default = from.default;
    }
}

fn merged(layers: impl Iterator<Item = Option<Fields>>) -> Fields {
    let mut out = Fields::default();
    for layer in layers.flatten() {
        merge(&mut out, &layer);
    }
    out
}

fn unique_names<'a, T: 'a>(
    lists: impl Iterator<Item = Option<&'a Vec<(String, T)>>>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for list in lists.flatten() {
        for (name, _) in list {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
    }
    names
}

/// `resolveProjectConfig`.
pub fn resolve(base: &ProjectConfig, local: Option<&ProjectConfig>, env: Environment) -> Resolved {
    let layers: Vec<&ProjectConfig> = match (env, local) {
        (Environment::Local, Some(local)) => vec![base, local],
        _ => vec![base],
    };
    let phase = |pick: fn(&ProjectConfig) -> Option<&Table>| {
        let f = merged(layers.iter().map(|l| fields_in(pick(l), env)));
        Phase {
            commands: to_commands(f.run.as_ref()),
            cwd: f.cwd,
        }
    };
    let terminals = unique_names(layers.iter().map(|l| l.terminals.as_ref()))
        .into_iter()
        .map(|name| {
            let f = merged(layers.iter().map(|l| {
                let t = l
                    .terminals
                    .as_ref()
                    .and_then(|ts| ts.iter().find(|(n, _)| *n == name).map(|(_, t)| t));
                fields_in(t, env)
            }));
            Terminal {
                commands: to_commands(f.run.as_ref()),
                default: f.default.unwrap_or(false),
                cwd: f.cwd,
                name,
            }
        })
        .collect();
    let ports = unique_names(layers.iter().map(|l| l.ports.as_ref()))
        .into_iter()
        .filter_map(|name| {
            let mut port = Port {
                default: None,
                label: None,
                preview: None,
            };
            for layer in &layers {
                if let Some((_, p)) = layer
                    .ports
                    .as_ref()
                    .and_then(|ps| ps.iter().find(|(n, _)| *n == name))
                {
                    if p.default.is_some() {
                        port.default = p.default;
                    }
                    if p.label.is_some() {
                        port.label.clone_from(&p.label);
                    }
                    if p.preview.is_some() {
                        port.preview = p.preview;
                    }
                }
            }
            Some(ResolvedPort {
                default: port.default?,
                label: port.label.unwrap_or_else(|| name.clone()),
                preview: port.preview.unwrap_or(false),
                name,
            })
        })
        .collect();
    Resolved {
        install: phase(|c| c.install.as_ref()),
        setup: phase(|c| c.setup.as_ref()),
        archive: phase(|c| c.archive.as_ref()),
        terminals,
        ports,
    }
}

/// `getDefaultTerminal`: the first `default = true` terminal with commands.
pub fn default_terminal(resolved: &Resolved) -> Option<&Terminal> {
    resolved
        .terminals
        .iter()
        .find(|t| t.default && !t.commands.is_empty())
}

// ── v1 ───────────────────────────────────────────────────────────────

/// `stringArray` (v1.ts): the strings of a list, `None` for no list or no strings.
fn string_array(v: Option<&Value>) -> Option<Vec<String>> {
    let strings: Vec<String> = v?
        .as_array()?
        .iter()
        .filter_map(|i| i.as_str().map(str::to_owned))
        .collect();
    (!strings.is_empty()).then_some(strings)
}

/// `fromV1Json`.
pub fn from_v1_json(json: &Value) -> ProjectConfig {
    let empty = Map::new();
    let source = json.as_object().unwrap_or(&empty);
    let cwd = source
        .get("cwd")
        .and_then(Value::as_str)
        .map(|c| js::trim(c).to_owned())
        .filter(|c| !c.is_empty());
    let with_cwd = |mut t: Table| {
        if cwd.is_some() {
            t.fields.cwd.clone_from(&cwd);
        }
        t
    };
    let mut config = ProjectConfig::default();
    let setup = string_array(source.get("setup"));
    let start = string_array(source.get("start"));
    if setup.is_some() || start.is_some() {
        config.setup = Some(with_cwd(Table {
            fields: Fields {
                run: setup.map(Command::Many),
                ..Fields::default()
            },
            cloud: Some(Fields {
                run: Some(Command::Many(start.unwrap_or_default())),
                ..Fields::default()
            }),
            local: None,
        }));
    }
    if let Some(teardown) = string_array(source.get("teardown")) {
        config.archive = Some(with_cwd(Table {
            fields: Fields {
                run: Some(Command::Many(teardown)),
                ..Fields::default()
            },
            cloud: Some(Fields {
                run: Some(Command::Many(Vec::new())),
                ..Fields::default()
            }),
            local: None,
        }));
    }
    if let Some(run) = string_array(source.get("run")) {
        let run = if run.len() == 1 {
            Command::One(run[0].clone())
        } else {
            Command::Many(run)
        };
        config.terminals = Some(vec![(
            "dev".into(),
            with_cwd(Table {
                fields: Fields {
                    run: Some(run),
                    default: Some(true),
                    cwd: None,
                },
                cloud: Some(Fields {
                    default: Some(false),
                    ..Fields::default()
                }),
                local: None,
            }),
        )]);
    }
    if let Some(ports) = source.get("ports").and_then(Value::as_array) {
        let ports: Vec<(String, Port)> = ports
            .iter()
            .filter_map(Value::as_f64)
            .filter(|p| p.fract() == 0.0 && (1.0..=65535.0).contains(p))
            .map(|p| {
                (
                    format!("p{}", js::number_to_string(p)),
                    Port {
                        default: Some(p),
                        label: None,
                        preview: Some(true),
                    },
                )
            })
            .collect();
        if !ports.is_empty() {
            config.ports = Some(ports);
        }
    }
    config
}

// ── JSON for the vectors ─────────────────────────────────────────────

/// A JavaScript number as JSON: whole numbers without a fraction.
pub fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

fn command_json(c: &Command) -> Value {
    match c {
        Command::One(s) => json!(s),
        Command::Many(list) => json!(list),
    }
}

fn fields_json(f: &Fields) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(run) = &f.run {
        out.insert("run".into(), command_json(run));
    }
    if let Some(d) = f.default {
        out.insert("default".into(), json!(d));
    }
    if let Some(cwd) = &f.cwd {
        out.insert("cwd".into(), json!(cwd));
    }
    out
}

impl Table {
    fn json(&self) -> Value {
        let mut out = fields_json(&self.fields);
        if let Some(c) = &self.cloud {
            out.insert("cloud".into(), Value::Object(fields_json(c)));
        }
        if let Some(l) = &self.local {
            out.insert("local".into(), Value::Object(fields_json(l)));
        }
        Value::Object(out)
    }
}

impl ProjectConfig {
    /// The object zod returns, for comparing with the original's.
    pub fn json(&self) -> Value {
        let mut out = Map::new();
        for (name, phase) in [
            ("install", &self.install),
            ("setup", &self.setup),
            ("archive", &self.archive),
        ] {
            if let Some(p) = phase {
                out.insert(name.into(), p.json());
            }
        }
        if let Some(ts) = &self.terminals {
            out.insert(
                "terminals".into(),
                Value::Object(ts.iter().map(|(n, t)| (n.clone(), t.json())).collect()),
            );
        }
        if let Some(ps) = &self.ports {
            let ports = ps
                .iter()
                .map(|(n, p)| {
                    let mut o = Map::new();
                    if let Some(d) = p.default {
                        o.insert("default".into(), js_number(d));
                    }
                    if let Some(l) = &p.label {
                        o.insert("label".into(), json!(l));
                    }
                    if let Some(v) = p.preview {
                        o.insert("preview".into(), json!(v));
                    }
                    (n.clone(), Value::Object(o))
                })
                .collect();
            out.insert("ports".into(), Value::Object(ports));
        }
        Value::Object(out)
    }
}

impl Phase {
    fn json(&self) -> Value {
        let mut out = json!({ "commands": self.commands });
        if let Some(cwd) = &self.cwd {
            out["cwd"] = json!(cwd);
        }
        out
    }
}

impl Terminal {
    pub fn json(&self) -> Value {
        let mut out =
            json!({ "name": self.name, "commands": self.commands, "default": self.default });
        if let Some(cwd) = &self.cwd {
            out["cwd"] = json!(cwd);
        }
        out
    }
}

impl Resolved {
    pub fn json(&self) -> Value {
        json!({
            "install": self.install.json(),
            "setup": self.setup.json(),
            "archive": self.archive.json(),
            "terminals": self.terminals.iter().map(Terminal::json).collect::<Vec<_>>(),
            "ports": self.ports.iter().map(|p| json!({
                "name": p.name, "default": js_number(p.default), "label": p.label, "preview": p.preview,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_column_count_as_smol_toml_counts_them() {
        assert_eq!(line_column("a = 1 b", 6), (1, 7));
        assert_eq!(line_column("x\r\ny", 3), (2, 1));
        assert_eq!(line_column("é\n😀x", 4), (2, 3));
    }
}
