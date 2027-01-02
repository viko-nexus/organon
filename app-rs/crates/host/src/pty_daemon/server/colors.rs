//! Colour queries answered by the daemon (`SessionStore/TerminalColors`): `OSC 4/10/11/12 ;?`
//! get a reply written back to the PTY at once, even with nobody attached, and the query is cut
//! from the output so a later replay cannot make a renderer answer it again. Byte for byte the
//! Node state machine, pinned by `tests/pty_daemon_server/vectors.json`.

use serde_json::Value;
use std::collections::HashMap;

const MAX_OSC_BYTES: usize = 16_384;

/// `DEFAULT_TERMINAL_ANSI` in `@organon/shared/terminal-colors`.
const DEFAULT_ANSI: [&str; 16] = [
    "#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf",
    "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec",
];

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ground,
    Escape,
    C2,
    Osc,
    OscEscape,
    Overflow,
}

/// A palette as `terminalColorsSchema` accepts it.
pub struct Palette {
    foreground: String,
    background: String,
    cursor: String,
    ansi: Option<Vec<String>>,
}

fn is_rgb(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

impl Palette {
    /// None when the schema would refuse it.
    pub fn parse(value: &Value) -> Option<Self> {
        let color = |key: &str| value[key].as_str().filter(|c| is_rgb(c)).map(str::to_owned);
        let ansi = match value.get("ansi") {
            None => None,
            Some(Value::Array(all)) if all.len() == 16 => Some(
                all.iter()
                    .map(|c| c.as_str().filter(|c| is_rgb(c)).map(str::to_owned))
                    .collect::<Option<Vec<_>>>()?,
            ),
            _ => return None,
        };
        Some(Self {
            foreground: color("foreground")?,
            background: color("background")?,
            cursor: color("cursor")?,
            ansi,
        })
    }

    fn fallback(light: bool) -> Self {
        let (ink, paper) = if light {
            ("#000000", "#ffffff")
        } else {
            ("#ffffff", "#000000")
        };
        Self {
            foreground: ink.into(),
            background: paper.into(),
            cursor: ink.into(),
            ansi: None,
        }
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `Number(digits)` for the indexes and command numbers compared below.
fn number(digits: &str) -> u64 {
    digits.bytes().fold(0u64, |n, b| {
        n.saturating_mul(10).saturating_add(u64::from(b - b'0'))
    })
}

fn hex2(n: u64) -> String {
    format!("{n:02x}")
}

/// `parseColor`: `#rgb` to `#rrrrggggbbbb` and `rgb:r/g/b` (1-4 digits each), to `#rrggbb`.
fn parse_color(value: &str) -> Option<String> {
    let hexes = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    let channels: Vec<String> = if let Some(digits) = value.strip_prefix('#') {
        if !hexes(digits) || ![3, 6, 9, 12].contains(&digits.len()) {
            return None;
        }
        let width = digits.len() / 3;
        (0..3)
            .map(|i| {
                let n = u64::from_str_radix(&digits[i * width..(i + 1) * width], 16).unwrap_or(0);
                hex2(if width == 1 {
                    n * 16
                } else {
                    n >> ((width - 2) * 4)
                })
            })
            .collect()
    } else {
        let rest = value
            .get(..4)
            .filter(|p| p.eq_ignore_ascii_case("rgb:"))
            .map(|_| &value[4..])?;
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() != 3
            || parts.iter().any(|p| !hexes(p) || p.len() > 4)
            || parts.iter().any(|p| p.len() != parts[0].len())
        {
            return None;
        }
        parts
            .iter()
            .map(|p| {
                let n = u64::from_str_radix(p, 16).unwrap_or(0);
                let most = 16u64.pow(u32::try_from(p.len()).unwrap_or(1)) - 1;
                // Math.round(n * 255 / most); `most` is odd, so there is never a tie.
                hex2((2 * n * 255 + most) / (2 * most))
            })
            .collect()
    };
    Some(format!("#{}", channels.concat()))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(*b)).collect()
}

fn bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// Where the OSC's own text starts: after `ESC ]` or after the two-byte C1 `0xc2 0x9d`.
fn introducer(raw: &[u8]) -> usize {
    if raw.first() == Some(&0x1b) {
        raw.iter().position(|b| *b == 0x5d).map_or(0, |at| at + 1)
    } else {
        2
    }
}

pub struct Colors {
    defaults: Vec<String>,
    overrides: HashMap<usize, String>,
    state: State,
    pending: Vec<u8>,
    previous_c2: bool,
}

impl Colors {
    /// The renderer's palette when the open named one, else the fallback for a light or dark
    /// theme.
    pub fn new(colors: Option<&Value>, light: bool) -> Self {
        let mut this = Self {
            defaults: Vec::new(),
            overrides: HashMap::new(),
            state: State::Ground,
            pending: Vec::new(),
            previous_c2: false,
        };
        this.configure(&Palette::fallback(light), false);
        if let Some(palette) = colors.and_then(Palette::parse) {
            this.configure(&palette, false);
        }
        this
    }

    /// A palette change drops what the programs set, unless it is the same palette.
    pub fn configure(&mut self, palette: &Palette, reset_overrides: bool) {
        let previous = std::mem::take(&mut self.defaults);
        let mut defaults: Vec<String> = match &palette.ansi {
            Some(ansi) => ansi.clone(),
            None => DEFAULT_ANSI.iter().map(|c| (*c).to_owned()).collect(),
        };
        const LEVELS: [u64; 6] = [0, 95, 135, 175, 215, 255];
        for n in 0..216usize {
            let channels = [n / 36, (n / 6) % 6, n % 6].map(|v| hex2(LEVELS[v]));
            defaults.push(format!("#{}", channels.concat()));
        }
        for i in 0..24u64 {
            defaults.push(format!("#{}", hex2(8 + i * 10).repeat(3)));
        }
        defaults.extend([
            palette.foreground.clone(),
            palette.background.clone(),
            palette.cursor.clone(),
        ]);
        let changed = previous.iter().enumerate().any(|(i, color)| {
            defaults
                .get(i)
                .is_none_or(|now| !color.eq_ignore_ascii_case(now))
        });
        if reset_overrides || changed {
            self.overrides.clear();
        }
        self.defaults = defaults;
    }

    pub fn feed(&mut self, chunk: &[u8], reply: &mut dyn FnMut(Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::with_capacity(chunk.len());
        let mut start = 0;
        let mut i = 0;
        while i < chunk.len() {
            let byte = chunk[i];
            let c1_end = self.previous_c2 && byte == 0x9c;
            self.previous_c2 = byte == 0xc2;
            match self.state {
                State::Ground => {
                    if byte == 0x1b || byte == 0xc2 {
                        out.extend_from_slice(&chunk[start..i]);
                        self.pending = vec![byte];
                        self.state = if byte == 0xc2 {
                            State::C2
                        } else {
                            State::Escape
                        };
                        start = i + 1;
                    }
                    i += 1;
                    continue;
                }
                State::C2 => {
                    if byte == 0x9d {
                        self.pending.push(byte);
                        self.state = State::Osc;
                        start = i + 1;
                        i += 1;
                    } else {
                        out.append(&mut self.pending);
                        self.state = State::Ground;
                    }
                    continue;
                }
                State::Overflow => {
                    if byte == 0x1b {
                        self.pending = vec![byte];
                        self.state = State::Escape;
                    } else if self.pending.last() == Some(&0xc2) && byte == 0x9d {
                        self.pending = vec![0xc2, byte];
                        self.state = State::Osc;
                    } else {
                        self.pending = if byte == 0xc2 { vec![byte] } else { Vec::new() };
                        if c1_end || matches!(byte, 0x18 | 0x1a | 7) {
                            self.state = State::Ground;
                        }
                    }
                    start = i + 1;
                    i += 1;
                    continue;
                }
                _ => {}
            }
            if self.state == State::Osc
                && self.pending.last() == Some(&0xc2)
                && (0x80..=0x9f).contains(&byte)
                && byte != 0x9c
            {
                out.extend_from_slice(&self.pending[..self.pending.len() - 1]);
                self.pending = vec![0xc2, byte];
                start = i + 1;
                if byte != 0x9d {
                    out.append(&mut self.pending);
                    self.state = State::Ground;
                }
                i += 1;
                continue;
            }
            if self.state == State::OscEscape && byte != 0x5c {
                let raw = std::mem::take(&mut self.pending);
                let ended = self.handle_osc(&raw, &[0x1b], reply);
                let keep = if ended.last() == Some(&0x1b) {
                    &ended[..ended.len() - 1]
                } else {
                    &ended[..]
                };
                out.extend_from_slice(keep);
                self.pending = vec![0x1b];
                self.state = State::Escape;
            }
            self.pending.push(byte);
            start = i + 1;
            i += 1;
            if self.state == State::Escape {
                if (byte < 0x20 && !matches!(byte, 0x18 | 0x1a | 0x1b)) || byte == 0x7f {
                    if self.pending.len() > MAX_OSC_BYTES {
                        out.append(&mut self.pending);
                        self.pending = vec![0x1b];
                    }
                } else if byte == 0xc2 {
                    out.extend_from_slice(&self.pending[..self.pending.len() - 1]);
                    self.pending = vec![byte];
                    self.state = State::C2;
                } else if byte == 0x5d {
                    self.state = State::Osc;
                } else if byte == 0x1b {
                    out.extend_from_slice(&self.pending[..self.pending.len() - 1]);
                    self.pending = vec![0x1b];
                } else {
                    if byte == 0x63 {
                        self.overrides.clear();
                    }
                    out.append(&mut self.pending);
                    self.state = State::Ground;
                }
                continue;
            }
            if byte == 7 || c1_end || (self.state == State::OscEscape && byte == 0x5c) {
                let raw = std::mem::take(&mut self.pending);
                let terminator: &[u8] = if byte == 7 {
                    &[7]
                } else if c1_end {
                    &[0xc2, 0x9c]
                } else {
                    &[0x1b, 0x5c]
                };
                out.extend(self.handle_osc(&raw, terminator, reply));
                self.state = State::Ground;
            } else if byte == 0x18 || byte == 0x1a || self.pending.len() > MAX_OSC_BYTES {
                let raw = std::mem::take(&mut self.pending);
                let text: Vec<u8> = raw[introducer(&raw).min(raw.len())..]
                    .iter()
                    .copied()
                    .filter(|b| *b >= 0x20)
                    .collect();
                let header = latin1(&text);
                let header = header.split(';').next().unwrap_or_default();
                let discard = raw.len() > MAX_OSC_BYTES
                    && is_digits(header)
                    && ([4, 10, 11, 12, 104, 110, 111, 112].contains(&number(header))
                        || (!raw.contains(&0x3b) && number(header) == 0));
                if discard {
                    self.state = State::Overflow;
                } else {
                    out.extend_from_slice(&raw);
                    self.state = State::Ground;
                }
            } else {
                self.state = if byte == 0x1b {
                    State::OscEscape
                } else {
                    State::Osc
                };
            }
        }
        out.extend_from_slice(&chunk[start.min(chunk.len())..]);
        out
    }

    fn color(&self, index: usize) -> &str {
        self.overrides
            .get(&index)
            .or_else(|| self.defaults.get(index))
            .map_or("#000000", String::as_str)
    }

    /// A reply ends as the query did when that was BEL, as xterm answers; ST otherwise. The Node
    /// daemon always ends it with ST (32-3).
    fn emit(&self, code: &str, index: usize, end: &[u8], reply: &mut dyn FnMut(Vec<u8>)) {
        let hex = self.color(index);
        let rgb: Vec<String> = [1, 3, 5]
            .iter()
            .map(|at| hex.get(*at..at + 2).unwrap_or_default().repeat(2))
            .collect();
        let end = if end == b"\x07" { "\x07" } else { "\x1b\\" };
        reply(format!("\x1b]{code};rgb:{}{end}", rgb.join("/")).into_bytes());
    }

    fn set(&mut self, index: usize, value: &str) {
        if let Some(color) = parse_color(value) {
            self.overrides.insert(index, color);
        }
    }

    fn handle_osc(&mut self, raw: &[u8], end: &[u8], reply: &mut dyn FnMut(Vec<u8>)) -> Vec<u8> {
        let intro = introducer(raw).min(raw.len());
        let mut empty_osc = raw[..intro].to_vec();
        empty_osc.push(7);
        let body_end = raw.len().saturating_sub(end.len()).max(intro);
        let body: Vec<u8> = raw[intro..body_end]
            .iter()
            .copied()
            .filter(|b| *b >= 0x20)
            .collect();
        let body = latin1(&body);
        let mut parts: Vec<&str> = body.split(';').collect();
        let identifier = parts.remove(0);
        let command = if is_digits(identifier) {
            number(identifier).to_string()
        } else {
            identifier.to_owned()
        };
        let terminator = latin1(end);
        match command.as_str() {
            "4" => {
                let mut retained: Vec<&str> = Vec::new();
                let mut queried = false;
                let mut i = 0;
                while i + 1 < parts.len() {
                    let (key, value) = (parts[i], parts[i + 1]);
                    let index = is_digits(key).then(|| number(key)).filter(|n| *n < 256);
                    match index {
                        Some(index) if value == "?" => {
                            self.emit(&format!("4;{index}"), index as usize, end, reply);
                            queried = true;
                        }
                        _ => {
                            if let Some(index) = index {
                                self.set(index as usize, value);
                            }
                            retained.extend([key, value]);
                        }
                    }
                    i += 2;
                }
                if parts.len() % 2 == 1 {
                    retained.push(parts[parts.len() - 1]);
                }
                if !queried {
                    return raw.to_vec();
                }
                if !retained.is_empty() {
                    empty_osc.extend(bytes(&format!("\x1b]4;{}{terminator}", retained.join(";"))));
                }
                empty_osc
            }
            "10" | "11" | "12" => {
                let first = number(&command) as usize;
                let mut retained = String::new();
                for (i, value) in parts.iter().enumerate().take(13 - first) {
                    let code = first + i;
                    if *value == "?" {
                        self.emit(&code.to_string(), 256 + code - 10, end, reply);
                    } else {
                        self.set(256 + code - 10, value);
                        retained.push_str(&format!("\x1b]{code};{value}{terminator}"));
                    }
                }
                if !parts.contains(&"?") {
                    return raw.to_vec();
                }
                empty_osc.extend(bytes(&retained));
                empty_osc
            }
            "104" => {
                if parts.concat().is_empty() {
                    self.overrides.retain(|index, _| *index >= 256);
                } else {
                    for part in parts.iter().filter(|p| is_digits(p)) {
                        let index = number(part);
                        if index < 256 {
                            self.overrides.remove(&(index as usize));
                        }
                    }
                }
                raw.to_vec()
            }
            "110" | "111" | "112" => {
                self.overrides
                    .remove(&(256 + number(&command) as usize - 110));
                raw.to_vec()
            }
            _ => raw.to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn bytes_of(value: &Value) -> Vec<u8> {
        bytes(value.as_str().unwrap())
    }

    /// Node's own answers for chosen and seeded random streams (`record.ts`).
    #[test]
    fn colour_queries_match_the_node_daemon() {
        let vectors: Value = serde_json::from_str(include_str!(
            "../../../tests/pty_daemon_server/vectors.json"
        ))
        .unwrap();
        for (n, case) in vectors["colors"].as_array().unwrap().iter().enumerate() {
            let colors = (!case["colors"].is_null()).then_some(&case["colors"]);
            let mut terminal = Colors::new(colors, case["light"] == true);
            for (step, todo) in case["steps"].as_array().unwrap().iter().enumerate() {
                let mut replies = Vec::new();
                let output = if let Some(feed) = todo.get("feed") {
                    terminal.feed(&bytes_of(feed), &mut |r| replies.push(r))
                } else {
                    if let Some(palette) = Palette::parse(&todo["configure"]) {
                        terminal.configure(&palette, todo["reset"] == true);
                    }
                    Vec::new()
                };
                assert_eq!(
                    output,
                    bytes_of(&case["outputs"][step]),
                    "case {n} step {step}: output"
                );
                // Node ends every reply with ST; this daemon answers a BEL query with BEL. Only a
                // step whose queries all ended in BEL (a BEL and no ST fed) is mapped back, so a
                // BEL reply to an ST query still fails.
                let fed = todo.get("feed").map(bytes_of).unwrap_or_default();
                let bel_only = fed.contains(&7)
                    && !fed.contains(&0x9c)
                    && !fed.windows(2).any(|w| w == b"\x1b\\");
                for reply in replies.iter_mut().filter(|_| bel_only) {
                    if reply.pop_if(|b| *b == 7).is_some() {
                        reply.extend_from_slice(b"\x1b\\");
                    }
                }
                let want: Vec<Vec<u8>> = case["replies"][step]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(bytes_of)
                    .collect();
                assert_eq!(replies, want, "case {n} step {step}: replies");
            }
        }
    }

    #[test]
    fn a_reply_ends_as_its_query_did() {
        let mut terminal = Colors::new(None, false);
        for (query, end) in [
            (&b"\x1b]11;?\x07"[..], &b"\x07"[..]),
            (b"\x1b]11;?\x1b\\", b"\x1b\\"),
            (b"\x1b]4;1;?\x07", b"\x07"),
        ] {
            let mut replies = Vec::new();
            terminal.feed(query, &mut |r| replies.push(r));
            assert_eq!(replies.len(), 1, "{query:?}");
            assert!(replies[0].ends_with(end), "{:?}", replies[0]);
            assert!(!replies[0][..replies[0].len() - end.len()].contains(&7));
        }
    }
}
