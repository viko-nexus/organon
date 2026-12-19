//! The terminal modes a reattaching renderer must be told about (pty-daemon's `TerminalModes`
//! and its `ControlSequenceScanner`): DEC private modes, insert mode, mouse tracking and its
//! encoding, the alternate screen, and the kitty keyboard flags with their stacks. The daemon
//! snapshots the same state when a replay ends; [`Modes::restore`] reads that snapshot.
//!
//! shortcut: the leaked-input-mode reclaimer is not ported. host-service runs it only with a
//! daemon that sends no mode snapshots, and the bundled daemon sends them; port it if an older
//! daemon must be served.

use serde_json::Value;

const DEC_MODES: [u32; 10] = [1, 6, 7, 25, 45, 66, 1004, 2004, 2026, 2031];
const MOUSE_MODES: [u32; 4] = [9, 1000, 1002, 1003];
const MAX_KEYBOARD_STACK: usize = 16;
const MAX_SEQUENCE_LENGTH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Parse {
    Ground,
    Escape,
    Csi,
    Osc,
    String,
}

/// `ControlSequenceScanner`: the escape, CSI and OSC sequences of a byte stream, kept across
/// chunks. A sequence longer than 256 characters is dropped (`None`).
#[derive(Clone, Debug)]
struct Scanner {
    state: Parse,
    sequence: Option<String>,
    utf8_remaining: u8,
    utf8_lead: u8,
}

impl Default for Scanner {
    fn default() -> Self {
        Self {
            state: Parse::Ground,
            sequence: Some(String::new()),
            utf8_remaining: 0,
            utf8_lead: 0,
        }
    }
}

enum Found {
    Escape(String, char),
    Csi(String, char),
}

impl Scanner {
    fn restore(snapshot: &Value) -> Self {
        let state = match snapshot["state"].as_str() {
            Some("escape") => Parse::Escape,
            Some("csi") => Parse::Csi,
            Some("osc") => Parse::Osc,
            Some("string") => Parse::String,
            _ => Parse::Ground,
        };
        Self {
            state,
            sequence: snapshot["sequence"].as_str().map(str::to_owned),
            utf8_remaining: snapshot["utf8Remaining"].as_u64().unwrap_or(0).min(3) as u8,
            utf8_lead: snapshot["utf8Lead"].as_u64().unwrap_or(0).min(255) as u8,
        }
    }

    fn feed(&mut self, bytes: &[u8], found: &mut Vec<Found>) {
        for &byte in bytes {
            if self.utf8_remaining > 0 && (0x80..=0xbf).contains(&byte) {
                self.utf8_remaining -= 1;
                if self.utf8_remaining == 0 {
                    let c1 = self.utf8_lead == 0xc2 && byte <= 0x9f;
                    self.consume(if c1 { byte } else { 0xa0 }, found);
                }
                continue;
            }
            if self.utf8_remaining > 0 {
                self.consume(0xa0, found);
            }
            self.utf8_remaining = 0;
            if (0xc2..=0xf4).contains(&byte) {
                self.utf8_lead = byte;
                self.utf8_remaining = match byte {
                    0xc2..=0xdf => 1,
                    0xe0..=0xef => 2,
                    _ => 3,
                };
                continue;
            }
            self.consume(if byte < 0x80 { byte } else { 0xa0 }, found);
        }
    }

    fn reset(&mut self, state: Parse) {
        self.state = state;
        self.sequence = Some(String::new());
    }

    fn consume(&mut self, byte: u8, found: &mut Vec<Found>) {
        if self.state == Parse::Ground && (0x20..0x80).contains(&byte) {
            return;
        }
        match byte {
            0x18 | 0x1a => return self.reset(Parse::Ground),
            // An OSC ended by ESC carries no mode; only the reclaimer read OSCs.
            0x1b => return self.reset(Parse::Escape),
            0x9b => return self.reset(Parse::Csi),
            0x9d => return self.reset(Parse::Osc),
            0x90 | 0x98 | 0x9e | 0x9f => return self.reset(Parse::String),
            0x9c => return self.reset(Parse::Ground),
            0x07 if self.state == Parse::Osc => return self.reset(Parse::Ground),
            _ => {}
        }
        if byte < 0x20 || byte == 0x7f {
            return;
        }
        let c = char::from(byte);
        let empty = self.sequence.as_deref() == Some("");
        match self.state {
            Parse::Escape => {
                if c == '[' && empty {
                    self.state = Parse::Csi;
                } else if c == ']' && empty {
                    self.state = Parse::Osc;
                } else if "PX^_".contains(c) && empty {
                    self.state = Parse::String;
                } else if (0x20..=0x2f).contains(&byte) {
                    self.append(c);
                } else {
                    if let Some(sequence) = self.sequence.take() {
                        found.push(Found::Escape(sequence, c));
                    }
                    self.reset(Parse::Ground);
                }
            }
            Parse::Osc => self.append(c),
            Parse::Csi => {
                if (0x40..=0x7e).contains(&byte) {
                    if let Some(sequence) = self.sequence.take() {
                        found.push(Found::Csi(sequence, c));
                    }
                    self.reset(Parse::Ground);
                } else {
                    self.append(c);
                }
            }
            Parse::Ground | Parse::String => {}
        }
    }

    fn append(&mut self, c: char) {
        if let Some(sequence) = &mut self.sequence {
            // Counted in characters, as the original counts UTF-16 units of Latin-1 text.
            if sequence.chars().count() < MAX_SEQUENCE_LENGTH {
                sequence.push(c);
            } else {
                self.sequence = None;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Keyboard {
    flags: u32,
    main_flags: u32,
    alt_flags: u32,
    main_stack: Vec<u32>,
    alt_stack: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
struct State {
    dec_modes: Vec<u32>,
    insert: bool,
    mouse_mode: u32,
    mouse_encoding: u32,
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

/// `TerminalModes`.
#[derive(Clone, Debug, Default)]
pub struct Modes {
    value: State,
    scanner: Scanner,
}

fn numbers(v: &Value) -> Vec<u32> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_u64)
                .map(|n| n.min(u64::from(u32::MAX)) as u32)
                .collect()
        })
        .unwrap_or_default()
}

fn number(v: &Value) -> u32 {
    v.as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32
}

impl Modes {
    /// The daemon's snapshot when a replay ended; one of another version is left alone, where
    /// host-service throws inside its replay callback.
    pub fn restore(&mut self, snapshot: &Value) {
        if snapshot["version"] != 1 {
            return;
        }
        let k = &snapshot["keyboard"];
        self.value = State {
            dec_modes: numbers(&snapshot["decModes"]),
            insert: snapshot["insert"] == true,
            mouse_mode: number(&snapshot["mouseMode"]),
            mouse_encoding: number(&snapshot["mouseEncoding"]),
            alternate: snapshot["alternate"] == true,
            keyboard: Keyboard {
                flags: number(&k["flags"]),
                main_flags: number(&k["mainFlags"]),
                alt_flags: number(&k["altFlags"]),
                main_stack: numbers(&k["mainStack"]),
                alt_stack: numbers(&k["altStack"]),
            },
        };
        self.scanner = Scanner::restore(&snapshot["parser"]);
    }

    pub fn is_enabled(&self, mode: u32) -> bool {
        self.value.dec_modes.contains(&mode)
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut found = Vec::new();
        self.scanner.feed(bytes, &mut found);
        for sequence in found {
            match sequence {
                Found::Escape(sequence, c) => self.escape(&sequence, c),
                Found::Csi(sequence, c) => self.csi(&sequence, c),
            }
        }
    }

    /// `buildPreamble`: the sequences that set a fresh renderer to these modes.
    pub fn preamble(&self) -> Vec<u8> {
        let mut out = String::new();
        for mode in DEC_MODES {
            let enabled = self.is_enabled(mode);
            // DECOM homes the cursor; synchronized output suspends rendering.
            if (mode == 6 && !enabled) || (mode == 2026 && enabled) {
                continue;
            }
            out += &format!("\x1b[?{mode}{}", if enabled { 'h' } else { 'l' });
        }
        out += if self.value.insert {
            "\x1b[4h"
        } else {
            "\x1b[4l"
        };
        out += &match self.value.mouse_mode {
            0 => "\x1b[?1003l".to_owned(),
            mode => format!("\x1b[?{mode}h"),
        };
        out += &match self.value.mouse_encoding {
            0 => "\x1b[?1006l".to_owned(),
            mode => format!("\x1b[?{mode}h"),
        };
        out += &format!("\x1b[={};1u", self.value.keyboard.flags);
        out.into_bytes()
    }

    fn escape(&mut self, sequence: &str, c: char) {
        if !sequence.is_empty() {
            return;
        }
        if c == 'c' {
            self.value = State::default();
        }
        if c == '=' || c == '>' {
            self.set_dec_mode(66, c == '=');
        }
    }

    fn csi(&mut self, sequence: &str, c: char) {
        if sequence == "!" && c == 'p' {
            let State {
                mouse_mode,
                mouse_encoding,
                alternate,
                ..
            } = self.value;
            self.value = State {
                mouse_mode,
                mouse_encoding,
                alternate,
                ..State::default()
            };
            return;
        }
        // `^([?<=>]?)([0-9;]*)$`
        let (prefix, rest) = match sequence.chars().next() {
            Some(p @ ('?' | '<' | '=' | '>')) => (Some(p), &sequence[1..]),
            _ => (None, sequence),
        };
        if !rest.bytes().all(|b| b.is_ascii_digit() || b == b';') {
            return;
        }
        // `Number("")` is 0, and a number past 2^31 - 1 is capped there.
        let params: Vec<u32> = rest
            .split(';')
            .take(32)
            .map(|n| {
                n.parse::<u64>()
                    .map_or(if n.is_empty() { 0 } else { 0x7fff_ffff }, |v| {
                        v.min(0x7fff_ffff)
                    }) as u32
            })
            .collect();
        match c {
            'h' | 'l' => {
                for &mode in &params {
                    match prefix {
                        Some('?') => self.set_dec_mode(mode, c == 'h'),
                        None if mode == 4 => self.value.insert = c == 'h',
                        _ => {}
                    }
                }
            }
            'u' => {
                let alternate = self.value.alternate;
                let keyboard = &mut self.value.keyboard;
                let flags = params.first().copied().unwrap_or(0);
                let stack = if alternate {
                    &mut keyboard.alt_stack
                } else {
                    &mut keyboard.main_stack
                };
                match prefix {
                    Some('>') => {
                        if stack.len() == MAX_KEYBOARD_STACK {
                            stack.remove(0);
                        }
                        stack.push(keyboard.flags);
                        keyboard.flags = flags;
                    }
                    Some('<') => {
                        for _ in 0..flags.max(1) {
                            let Some(top) = stack.pop() else { break };
                            keyboard.flags = top;
                        }
                        if stack.is_empty() {
                            keyboard.flags = 0;
                        }
                    }
                    Some('=') => match params.get(1).copied().filter(|m| *m != 0).unwrap_or(1) {
                        1 => keyboard.flags = flags,
                        2 => keyboard.flags |= flags,
                        3 => keyboard.flags &= !flags,
                        _ => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn set_dec_mode(&mut self, mode: u32, enabled: bool) {
        if DEC_MODES.contains(&mode) {
            self.value.dec_modes.retain(|m| *m != mode);
            if enabled {
                self.value.dec_modes.push(mode);
            }
        } else if MOUSE_MODES.contains(&mode) {
            self.value.mouse_mode = if enabled { mode } else { 0 };
        } else if mode == 1006 || mode == 1016 {
            self.value.mouse_encoding = if enabled { mode } else { 0 };
        } else if [47, 1047, 1049].contains(&mode) {
            let keyboard = &mut self.value.keyboard;
            if enabled {
                keyboard.main_flags = keyboard.flags;
                keyboard.flags = keyboard.alt_flags;
            } else {
                keyboard.alt_flags = keyboard.flags;
                keyboard.flags = keyboard.main_flags;
            }
            self.value.alternate = enabled;
        }
    }
}
