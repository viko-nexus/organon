//! The terminal's input modes, tracked from its output (`TerminalModes`, its
//! `ControlSequenceScanner` and `@organon/shared/leaked-input-mode-reclaim`), so a renderer that
//! attaches later gets them with the replay, and a killed TUI's leaked modes are disarmed at the
//! next shell prompt. Pinned to Node by `tests/pty_daemon_server/vectors.json`.

use serde_json::{Value, json};

const DEC_MODES: [i64; 10] = [1, 6, 7, 25, 45, 66, 1004, 2004, 2026, 2031];
const MOUSE_MODES: [i64; 4] = [9, 1000, 1002, 1003];
const MAX_KEYBOARD_STACK: usize = 16;
const MAX_SEQUENCE_LENGTH: usize = 256;
const SHELL_READY: &str = "777;organon-shell-ready";

#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Ground,
    Escape,
    Csi,
    Osc,
    Text,
}

enum Sequence {
    Escape(String, char),
    Csi(String, char),
    Osc(String),
}

/// Tokenizes ESC, CSI, OSC and string sequences; `sequence` is None once one grew too long.
struct Scanner {
    state: Scan,
    sequence: Option<String>,
    utf8_remaining: u8,
    utf8_lead: u8,
}

impl Scanner {
    fn snapshot(&self) -> Value {
        let state = match self.state {
            Scan::Ground => "ground",
            Scan::Escape => "escape",
            Scan::Csi => "csi",
            Scan::Osc => "osc",
            Scan::Text => "string",
        };
        json!({
            "state": state,
            "sequence": self.sequence,
            "utf8Remaining": self.utf8_remaining,
            "utf8Lead": self.utf8_lead,
        })
    }

    /// One byte after UTF-8 folding: C1 controls as themselves, other non-ASCII as 0xa0.
    fn consume(&mut self, byte: u8) -> Option<Sequence> {
        if self.state == Scan::Ground && (0x20..0x80).contains(&byte) {
            return None;
        }
        let reset = |this: &mut Self, state| {
            this.state = state;
            this.sequence = Some(String::new());
        };
        if byte == 0x18 || byte == 0x1a {
            reset(self, Scan::Ground);
            return None;
        }
        if byte == 0x1b {
            let ended = self.finish_osc();
            reset(self, Scan::Escape);
            return ended;
        }
        if byte == 0x9b {
            reset(self, Scan::Csi);
            return None;
        }
        if [0x90, 0x98, 0x9d, 0x9e, 0x9f].contains(&byte) {
            reset(self, if byte == 0x9d { Scan::Osc } else { Scan::Text });
            return None;
        }
        if byte == 0x9c || (byte == 7 && self.state == Scan::Osc) {
            let ended = self.finish_osc();
            reset(self, Scan::Ground);
            return ended;
        }
        if byte < 0x20 || byte == 0x7f {
            return None;
        }
        let ch = char::from(byte);
        let empty = self.sequence.as_deref() == Some("");
        match self.state {
            Scan::Escape => {
                if ch == '[' && empty {
                    self.state = Scan::Csi;
                } else if ch == ']' && empty {
                    self.state = Scan::Osc;
                } else if "PX^_".contains(ch) && empty {
                    self.state = Scan::Text;
                } else if (0x20..=0x2f).contains(&byte) {
                    self.append(ch);
                } else {
                    let done = self.sequence.take().map(|s| Sequence::Escape(s, ch));
                    reset(self, Scan::Ground);
                    return done;
                }
            }
            Scan::Osc => self.append(ch),
            Scan::Csi => {
                if (0x40..=0x7e).contains(&byte) {
                    let done = self.sequence.take().map(|s| Sequence::Csi(s, ch));
                    reset(self, Scan::Ground);
                    return done;
                }
                self.append(ch);
            }
            Scan::Ground | Scan::Text => {}
        }
        None
    }

    fn finish_osc(&self) -> Option<Sequence> {
        if self.state != Scan::Osc {
            return None;
        }
        self.sequence.clone().map(Sequence::Osc)
    }

    fn append(&mut self, ch: char) {
        if let Some(sequence) = &mut self.sequence {
            if sequence.chars().count() < MAX_SEQUENCE_LENGTH {
                sequence.push(ch);
            } else {
                self.sequence = None;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Leak {
    armed: bool,
    shell_owned: bool,
    pending: bool,
}

/// Kitty keyboard, mouse and focus, in that order.
const LEAKABLE: [&str; 3] = ["kitty", "mouse", "focus"];
const DISARM: [&str; 3] = ["\x1b[<255u\x1b[=0;1u", "\x1b[?1003l", "\x1b[?1004l"];

/// `createLeakedInputModeReclaimer`: modes armed before the first prompt marker are the shell's
/// own and never reclaimed.
#[derive(Default)]
struct Reclaimer {
    saw_marker: bool,
    modes: [Leak; 3],
}

impl Reclaimer {
    fn note_arm(&mut self, mode: usize, armed: bool) {
        let saw_marker = self.saw_marker;
        let leak = &mut self.modes[mode];
        leak.armed = armed;
        if armed {
            leak.pending = false;
            if !saw_marker {
                leak.shell_owned = true;
            }
        } else {
            leak.shell_owned = false;
        }
    }

    fn note_shell_ready(&mut self) {
        self.saw_marker = true;
        for leak in &mut self.modes {
            if leak.armed && !leak.shell_owned {
                leak.pending = true;
                leak.armed = false;
            }
        }
    }

    fn collect_disarm(&mut self) -> String {
        let mut disarm = String::new();
        for (leak, bytes) in self.modes.iter_mut().zip(DISARM) {
            if leak.pending && !leak.armed {
                disarm.push_str(bytes);
            }
            leak.pending = false;
        }
        disarm
    }

    fn snapshot(&self) -> Value {
        let modes: Vec<Value> = LEAKABLE
            .iter()
            .zip(&self.modes)
            .map(|(name, l)| {
                json!([name, {"armed": l.armed, "shellOwned": l.shell_owned, "pending": l.pending}])
            })
            .collect();
        json!({"sawMarker": self.saw_marker, "modes": modes})
    }
}

const KITTY: usize = 0;
const MOUSE: usize = 1;
const FOCUS: usize = 2;

#[derive(Clone, Default)]
struct Keyboard {
    flags: i64,
    main_flags: i64,
    alt_flags: i64,
    main_stack: Vec<i64>,
    alt_stack: Vec<i64>,
}

#[derive(Clone)]
struct State {
    dec_modes: Vec<i64>,
    insert: bool,
    mouse_mode: i64,
    mouse_encoding: i64,
    alternate: bool,
    keyboard: Keyboard,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dec_modes: vec![7, 25],
            insert: false,
            mouse_mode: 0,
            mouse_encoding: 0,
            alternate: false,
            keyboard: Keyboard::default(),
        }
    }
}

pub struct Modes {
    value: State,
    reclaimer: Reclaimer,
    scanner: Scanner,
}

impl Default for Modes {
    fn default() -> Self {
        Self {
            value: State::default(),
            reclaimer: Reclaimer::default(),
            scanner: Scanner {
                state: Scan::Ground,
                sequence: Some(String::new()),
                utf8_remaining: 0,
                utf8_lead: 0,
            },
        }
    }
}

/// `CSI` parameters: `prefix` one of `?<=>` or none, then digits and `;`, else no match.
fn csi_params(sequence: &str) -> Option<(&str, Vec<i64>)> {
    let (prefix, rest) = match sequence.chars().next() {
        Some(c @ ('?' | '<' | '=' | '>')) => sequence.split_at(c.len_utf8()),
        _ => ("", sequence),
    };
    if !rest.bytes().all(|b| b.is_ascii_digit() || b == b';') {
        return None;
    }
    let params = rest
        .split(';')
        .take(32)
        .map(|n| {
            let n = n.bytes().fold(0i64, |v, b| {
                v.saturating_mul(10).saturating_add(i64::from(b - b'0'))
            });
            n.min(0x7fff_ffff)
        })
        .collect();
    Some((prefix, params))
}

impl Modes {
    pub fn snapshot(&self) -> Value {
        let v = &self.value;
        let k = &v.keyboard;
        json!({
            "version": 1,
            "decModes": v.dec_modes,
            "insert": v.insert,
            "mouseMode": v.mouse_mode,
            "mouseEncoding": v.mouse_encoding,
            "alternate": v.alternate,
            "keyboard": {
                "flags": k.flags,
                "mainFlags": k.main_flags,
                "altFlags": k.alt_flags,
                "mainStack": k.main_stack,
                "altStack": k.alt_stack,
            },
            "parser": self.scanner.snapshot(),
            "reclaimer": self.reclaimer.snapshot(),
        })
    }

    /// Bytes for the renderer that turn off modes a killed TUI left on; empty when none leaked.
    pub fn collect_disarm(&mut self) -> Vec<u8> {
        self.reclaimer.collect_disarm().into_bytes()
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.scanner.utf8_remaining > 0 && (0x80..=0xbf).contains(&byte) {
                self.scanner.utf8_remaining -= 1;
                if self.scanner.utf8_remaining == 0 {
                    let c1 = self.scanner.utf8_lead == 0xc2 && byte <= 0x9f;
                    self.consume(if c1 { byte } else { 0xa0 });
                }
                continue;
            }
            if self.scanner.utf8_remaining > 0 {
                self.consume(0xa0);
            }
            self.scanner.utf8_remaining = 0;
            if (0xc2..=0xf4).contains(&byte) {
                self.scanner.utf8_lead = byte;
                self.scanner.utf8_remaining = match byte {
                    0xc2..=0xdf => 1,
                    0xe0..=0xef => 2,
                    _ => 3,
                };
                continue;
            }
            self.consume(if byte < 0x80 { byte } else { 0xa0 });
        }
    }

    fn consume(&mut self, byte: u8) {
        match self.scanner.consume(byte) {
            Some(Sequence::Escape(sequence, last)) => self.apply_escape(&sequence, last),
            Some(Sequence::Csi(sequence, last)) => self.apply_csi(&sequence, last),
            Some(Sequence::Osc(sequence)) if sequence == SHELL_READY => {
                self.reclaimer.note_shell_ready();
            }
            _ => {}
        }
    }

    fn apply_escape(&mut self, sequence: &str, last: char) {
        if !sequence.is_empty() {
            return;
        }
        if last == 'c' {
            self.value = State::default();
            self.reclaimer = Reclaimer::default();
        }
        if last == '=' || last == '>' {
            self.set_dec_mode(66, last == '=');
        }
    }

    fn apply_csi(&mut self, sequence: &str, last: char) {
        if sequence == "!" && last == 'p' {
            let old = &self.value;
            self.value = State {
                mouse_mode: old.mouse_mode,
                mouse_encoding: old.mouse_encoding,
                alternate: old.alternate,
                ..State::default()
            };
            self.reclaimer = Reclaimer::default();
            return;
        }
        let Some((prefix, params)) = csi_params(sequence) else {
            return;
        };
        match last {
            'h' | 'l' => {
                for mode in params {
                    if prefix == "?" {
                        self.set_dec_mode(mode, last == 'h');
                    } else if prefix.is_empty() && mode == 4 {
                        self.value.insert = last == 'h';
                    }
                }
            }
            'u' => {
                let alternate = self.value.alternate;
                let keyboard = &mut self.value.keyboard;
                let stack = if alternate {
                    &mut keyboard.alt_stack
                } else {
                    &mut keyboard.main_stack
                };
                let flags = params.first().copied().unwrap_or(0);
                match prefix {
                    ">" => {
                        if stack.len() == MAX_KEYBOARD_STACK {
                            stack.remove(0);
                        }
                        stack.push(keyboard.flags);
                        keyboard.flags = flags;
                        self.reclaimer.note_arm(KITTY, true);
                    }
                    "<" => {
                        let mut popped = 0;
                        while popped < flags.max(1) && !stack.is_empty() {
                            keyboard.flags = stack.pop().unwrap_or(0);
                            popped += 1;
                        }
                        if stack.is_empty() {
                            keyboard.flags = 0;
                        }
                        let on = keyboard.flags != 0;
                        self.reclaimer.note_arm(KITTY, on);
                    }
                    "=" => {
                        self.reclaimer.note_arm(KITTY, flags != 0);
                        match params.get(1).copied().filter(|m| *m != 0).unwrap_or(1) {
                            1 => keyboard.flags = flags,
                            2 => keyboard.flags |= flags,
                            3 => keyboard.flags &= !flags,
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn set_dec_mode(&mut self, mode: i64, enabled: bool) {
        if MOUSE_MODES.contains(&mode) {
            self.reclaimer.note_arm(MOUSE, enabled);
        }
        if mode == 1004 {
            self.reclaimer.note_arm(FOCUS, enabled);
        }
        let value = &mut self.value;
        if DEC_MODES.contains(&mode) {
            value.dec_modes.retain(|m| *m != mode);
            if enabled {
                value.dec_modes.push(mode);
            }
        } else if MOUSE_MODES.contains(&mode) {
            value.mouse_mode = if enabled { mode } else { 0 };
        } else if mode == 1006 || mode == 1016 {
            value.mouse_encoding = if enabled { mode } else { 0 };
        } else if [47, 1047, 1049].contains(&mode) {
            let keyboard = &mut value.keyboard;
            if enabled {
                keyboard.main_flags = keyboard.flags;
                keyboard.flags = keyboard.alt_flags;
            } else {
                keyboard.alt_flags = keyboard.flags;
                keyboard.flags = keyboard.main_flags;
            }
            value.alternate = enabled;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Modes;
    use serde_json::Value;

    fn bytes(value: &Value) -> Vec<u8> {
        value.as_str().unwrap().chars().map(|c| c as u8).collect()
    }

    /// Node's own snapshots and disarms for chosen and seeded random streams (`record.ts`).
    #[test]
    fn modes_match_the_node_daemon() {
        let vectors: Value = serde_json::from_str(include_str!(
            "../../../tests/pty_daemon_server/vectors.json"
        ))
        .unwrap();
        for (n, case) in vectors["modes"].as_array().unwrap().iter().enumerate() {
            let mut modes = Modes::default();
            for (step, chunk) in case["chunks"].as_array().unwrap().iter().enumerate() {
                modes.feed(&bytes(chunk));
                assert_eq!(
                    modes.collect_disarm(),
                    bytes(&case["disarms"][step]),
                    "case {n} step {step}: disarm"
                );
            }
            assert_eq!(modes.snapshot(), case["snapshot"], "case {n}: snapshot");
        }
    }
}
