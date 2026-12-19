//! The screen a session keeps beside its clients (terminal-mode-tracker.ts, with
//! `@xterm/headless`): what a reattaching renderer is told of the modes, where the cursor is for
//! a cursor query, and the screen and recent scrollback as text. Also a transcript rebuilt from
//! the retained stream (terminal-transcript.ts) and its bounds (shared session-handoff.ts).
//!
//! The emulator is `vt100` instead of xterm. Two known differences: a width change does not
//! reflow wrapped lines, and lengths here count characters where the original counts UTF-16
//! units (so an emoji is one, not two). xterm reads a C1 control sent as UTF-8 (`U+009B` for
//! CSI) as the control; `vt100` drops it, so [`C1`] rewrites those to their `ESC` forms first.

use super::modes::Modes;
use super::session::Mirror;
use serde::Serialize;
use serde_json::Value;
use std::num::NonZeroU16;

/// Scrollback the mirror keeps, so a snapshot of a plain shell has some history.
const SCROLLBACK: usize = 1000;
/// Scrollback the transcript replay keeps; it only reads the viewport.
const REPLAY_SCROLLBACK: usize = 200;
const MAX_HISTORY_ROWS: usize = 20_000;
const MAX_SAMPLES: usize = 4000;
const MIN_UNITS_BETWEEN_MARKER_CUTS: usize = 32;
const HARD_CHUNK_CAP: usize = 64 * 1024;
/// `TERMINAL_HANDOFF_MAX_CHARS`.
pub const HANDOFF_MAX_CHARS: usize = 36_000;
pub const TRUNCATION_NOTICE: &str = "[earlier output omitted]";

/// The largest grid the mirror keeps: `vt100` allocates every cell up front, so a client asking
/// for 65535 x 65535 would take the host down.
// shortcut: wider or taller terminals mirror only this much; raise it if a real one is cut.
const MAX_MIRROR: u16 = 1000;

fn size(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n.min(MAX_MIRROR)).unwrap_or(NonZeroU16::MIN)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub cols: u16,
    pub rows: u16,
    /// The buffer as text: the alternate screen for a TUI, else scrollback and screen.
    pub text: String,
}

/// Rewrites UTF-8 C1 controls (`C2 80`..`C2 9F`) as `ESC` and the matching final byte, holding a
/// `C2` a chunk ends on until the next one.
#[derive(Default)]
struct C1 {
    held: bool,
}

impl C1 {
    fn rewrite(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut input = Vec::with_capacity(bytes.len() + 1);
        if std::mem::take(&mut self.held) {
            input.push(0xC2);
        }
        input.extend_from_slice(bytes);
        let mut out = Vec::with_capacity(input.len());
        let mut i = 0;
        while i < input.len() {
            // 0xC2 is only ever a lead byte, never a continuation.
            if input[i] == 0xC2 {
                match input.get(i + 1) {
                    None => {
                        self.held = true;
                        break;
                    }
                    Some(&next @ 0x80..=0x9F) => {
                        out.extend_from_slice(&[0x1B, next - 0x40]);
                        i += 2;
                        continue;
                    }
                    Some(_) => {}
                }
            }
            out.push(input[i]);
            i += 1;
        }
        out
    }
}

/// One visible row as `translateToString(true)` gives it: blank cells after the last written
/// one are dropped, written spaces are kept.
fn row_text(screen: &vt100::Screen, row: u16, cols: u16) -> String {
    let mut text = String::new();
    let mut written = 0;
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            break;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        if cell.has_contents() {
            text.push_str(cell.contents());
            written = text.len();
        } else {
            text.push(' ');
        }
    }
    text.truncate(written);
    text
}

/// Every line of the active buffer, scrollback first.
fn buffer_lines(screen: &mut vt100::Screen) -> Vec<String> {
    let (rows, cols) = screen.size();
    let (rows, cols) = (usize::from(rows.get()), cols.get());
    let len = screen.scrollback_len();
    let mut lines = Vec::with_capacity(len + rows);
    // A scrollback offset shows the rows from that far above the screen.
    let mut start = 0;
    while start < len {
        screen.set_scrollback(len - start);
        let page = (len - start).min(rows);
        lines.extend((0..page).map(|r| row_text(screen, r as u16, cols)));
        start += page;
    }
    screen.set_scrollback(0);
    lines.extend((0..rows).map(|r| row_text(screen, r as u16, cols)));
    lines
}

/// The viewport, without trailing blank rows (`readViewport`).
fn viewport(screen: &vt100::Screen) -> Vec<String> {
    let cols = screen.size().1.get();
    let mut rows: Vec<String> = screen
        .rows(0, cols)
        .map(|r| r.trim_end().to_owned())
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// The screen mirror: a `vt100` screen fed every byte, and the modes beside it.
pub struct VtMirror {
    parser: vt100::Parser,
    modes: Modes,
    c1: C1,
}

impl VtMirror {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            parser: vt100::Parser::new(size(rows), size(cols), SCROLLBACK),
            modes: Modes::default(),
            c1: C1::default(),
        }
    }
}

impl Mirror for VtMirror {
    fn feed(&mut self, bytes: &[u8]) {
        self.modes.feed(bytes);
        let bytes = self.c1.rewrite(bytes);
        self.parser.process(&bytes);
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let (r, c) = self.parser.screen().size();
        if (c, r) != (size(cols), size(rows)) {
            self.parser.set_size(size(rows), size(cols));
        }
    }

    fn restore_modes(&mut self, modes: &Value) {
        self.modes.restore(modes);
    }

    fn preamble(&self) -> Option<Vec<u8>> {
        Some(self.modes.preamble())
    }

    fn focus_reporting(&self) -> bool {
        self.modes.is_enabled(1004)
    }

    fn bracketed_paste(&self) -> bool {
        self.modes.is_enabled(2004)
    }

    fn cursor(&self) -> (u16, u16) {
        let (row, col) = self.parser.screen().cursor_position();
        (col, row)
    }

    fn text(&mut self, max_lines: Option<usize>) -> String {
        let mut lines = buffer_lines(self.parser.screen_mut());
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let start = max_lines
            .filter(|m| *m > 0)
            .map_or(0, |m| lines.len().saturating_sub(m));
        lines[start..].join("\n")
    }
}

/// Appends `rows` after the run the history already ends with (`appendWithoutOverlap`).
fn append_without_overlap(history: &mut Vec<String>, rows: Vec<String>, limit: usize) {
    let max = history.len().min(rows.len()).min(limit);
    for size in (1..=max).rev() {
        if history[history.len() - size..] == rows[..size] {
            history.extend(rows.into_iter().skip(size));
            return;
        }
    }
    history.extend(rows);
}

const REPAINT_MARKERS: [&str; 5] = ["\x1b[H", "\x1b[2J", "\x1b[3J", "\x1b[1;1H", "\x1b[?1049h"];

/// `splitForSampling`: chunks that never scroll more than half a screen past a sample, and
/// that end at a repaint. As in host-service, `MAX_SAMPLES` only widens the size cap: a stream
/// of bare newlines still cuts every half screen.
fn split_for_sampling(stream: &[char], cols: u16, rows: u16) -> Vec<String> {
    let lines_per_chunk = usize::from(rows / 2).max(1);
    let width_safe = (usize::from(cols) * usize::from(rows) / 4).max(256);
    let chunk_cap = width_safe.max(stream.len().div_ceil(MAX_SAMPLES));
    let starts_with = |at: usize, marker: &str| {
        marker
            .chars()
            .enumerate()
            .all(|(k, c)| stream.get(at + k) == Some(&c))
    };
    let mut chunks = Vec::new();
    let (mut start, mut newlines, mut i) = (0, 0, 0);
    while i < stream.len() {
        let mut cut_after = None;
        if stream[i] == '\n' {
            newlines += 1;
            if newlines >= lines_per_chunk || i - start + 1 >= chunk_cap {
                cut_after = Some(i);
            }
        } else if stream[i] == '\x1b'
            && let Some(marker) = REPAINT_MARKERS.iter().find(|m| starts_with(i, m))
            && i - start >= MIN_UNITS_BETWEEN_MARKER_CUTS
        {
            cut_after = Some(i + marker.chars().count() - 1);
        }
        if cut_after.is_none() && i - start + 1 >= HARD_CHUNK_CAP {
            cut_after = Some(i);
        }
        if let Some(end) = cut_after {
            chunks.push(stream[start..=end].iter().collect());
            start = end + 1;
            newlines = 0;
            i = end + 1;
            continue;
        }
        i += 1;
    }
    if start < stream.len() {
        chunks.push(stream[start..].iter().collect());
    }
    chunks
}

/// `reconstructTerminalTranscript`: the stream replayed through an emulator, its viewport
/// sampled and the samples stitched on their overlap, so a TUI's repaints read as lines.
pub fn reconstruct_transcript(stream: &str, cols: u16, rows: u16) -> String {
    let mut parser = vt100::Parser::new(size(rows), size(cols), REPLAY_SCROLLBACK);
    let chars: Vec<char> = stream.chars().collect();
    let mut history = Vec::new();
    for chunk in split_for_sampling(&chars, cols, rows) {
        parser.process(&C1::default().rewrite(chunk.as_bytes()));
        append_without_overlap(&mut history, viewport(parser.screen()), usize::from(rows));
        // Cut in batches: stitching only reads the last screen, so the result is the same.
        if history.len() > 2 * MAX_HISTORY_ROWS {
            history.drain(..history.len() - MAX_HISTORY_ROWS);
        }
    }
    if history.len() > MAX_HISTORY_ROWS {
        history.drain(..history.len() - MAX_HISTORY_ROWS);
    }
    history.join("\n")
}

/// `boundTranscriptText`: the newest `max` characters from a line start, saying so.
pub fn bound_transcript(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let tail = |n: usize| text.chars().skip(count - n).collect::<String>();
    let Some(budget) = max
        .checked_sub(TRUNCATION_NOTICE.len() + 1)
        .filter(|b| *b >= 1)
    else {
        return tail(max);
    };
    let tail = tail(budget);
    let whole = match tail.find('\n') {
        Some(at) => &tail[at + 1..],
        None => &tail,
    };
    format!("{TRUNCATION_NOTICE}\n{whole}")
}

/// `stripTerminalControlSequences`.
fn strip_control_sequences(value: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static OSC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b\][^\x07]*?(?:\x07|\x1b\\)").expect("valid"));
    static DCS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\x1bP.*?\x1b\\").expect("valid"));
    static CSI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("valid"));
    static TWO_BYTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b[@-_]").expect("valid"));
    static TRAILING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+\n").expect("valid"));
    static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{4,}").expect("valid"));
    let text = OSC.replace_all(value, "");
    let text = DCS.replace_all(&text, "");
    let text = CSI.replace_all(&text, "");
    let text = TWO_BYTE.replace_all(&text, "");
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text: String = text
        .chars()
        .filter(|&c| {
            let code = u32::from(c);
            c == '\n' || c == '\t' || (code >= 32 && code != 127 && !(128..=159).contains(&code))
        })
        .collect();
    let text = TRAILING.replace_all(&text, "\n");
    let text = BLANKS.replace_all(&text, "\n\n\n");
    // `String.prototype.trim` and Rust's `trim` both take Unicode white space.
    text.trim().to_owned()
}

/// `buildBoundedTerminalSessionTranscript`: a tail wide enough to clean down to `max`.
pub fn bounded_session_transcript(raw: &str, max: usize) -> Option<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut window = max.saturating_mul(4);
    let cleaned = loop {
        let from = chars.len().saturating_sub(window);
        let cleaned = strip_control_sequences(&chars[from..].iter().collect::<String>());
        if cleaned.chars().count() >= max || window >= chars.len() {
            break cleaned;
        }
        window = window.saturating_mul(4);
    };
    (!cleaned.is_empty()).then(|| bound_transcript(&cleaned, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_huge_terminal_is_mirrored_at_a_bounded_size() {
        let mut mirror = VtMirror::new(u16::MAX, u16::MAX);
        assert_eq!(mirror.parser.screen().size().1.get(), MAX_MIRROR);
        mirror.resize(u16::MAX, 10);
        assert_eq!(mirror.parser.screen().size().0.get(), 10);
        let rows: String = (0..30_000).map(|i| format!("{i}\n")).collect();
        let text = reconstruct_transcript(&rows.replace('\n', "\r\n"), 20, 10);
        assert_eq!(text.lines().count(), MAX_HISTORY_ROWS);
        assert!(text.ends_with("29999"));
    }

    #[test]
    fn a_c1_control_split_across_chunks_is_still_read() {
        let mut c1 = C1::default();
        assert_eq!(c1.rewrite(b"a\xC2"), b"a");
        assert_eq!(c1.rewrite(b"\x9B2Jb\xC2\xA9"), b"\x1b[2Jb\xC2\xA9");
        let mut mirror = VtMirror::new(10, 3);
        mirror.feed("x\u{9b}3;5Hy".as_bytes());
        assert_eq!(mirror.text(None), "x\n\n    y");
    }

    /// tests/terminal: host-service's mirror (xterm) ran mirror_scenario.json for
    /// mirror_recording.json (re-record: `cd app/packages/host-service &&
    /// bun ../../../app-rs/crates/host/tests/terminal/record_mirror.ts`).
    #[test]
    fn the_mirror_matches_host_service_s_recording() {
        let scenario: Value =
            serde_json::from_str(include_str!("../../tests/terminal/mirror_scenario.json"))
                .unwrap();
        let recording: Value =
            serde_json::from_str(include_str!("../../tests/terminal/mirror_recording.json"))
                .unwrap();
        let mut mismatches = Vec::new();
        let mut check = |what: String, ours: Value, theirs: &Value| {
            if ours != *theirs {
                mismatches.push(format!("{what}:\n  rust: {ours}\n  node: {theirs}"));
            }
        };
        for (case, recorded) in scenario["trackers"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["trackers"].as_array().unwrap())
        {
            let n = |k: &str| case[k].as_u64().unwrap() as u16;
            let mut mirror = VtMirror::new(n("cols"), n("rows"));
            // A known difference is recorded to show what xterm does, not compared.
            let divergent = case["divergent"].is_string();
            if !recorded["restored"].is_null() {
                mirror.restore_modes(&recorded["restored"]);
            }
            for (i, (step, expected)) in case["steps"]
                .as_array()
                .unwrap()
                .iter()
                .zip(recorded["steps"].as_array().unwrap())
                .enumerate()
            {
                if let Some(text) = step["feed"].as_str() {
                    mirror.feed(text.as_bytes());
                }
                if let Some(size) = step["resize"].as_array() {
                    mirror.resize(
                        size[0].as_u64().unwrap() as u16,
                        size[1].as_u64().unwrap() as u16,
                    );
                }
                let (rows, cols) = mirror.parser.screen().size();
                let (x, y) = mirror.cursor();
                if divergent {
                    continue;
                }
                let label = format!("{} step {i}", case["name"]);
                check(
                    format!("{label} preamble"),
                    String::from_utf8(mirror.preamble().unwrap())
                        .unwrap()
                        .into(),
                    &expected["preamble"],
                );
                check(
                    format!("{label} bracketed"),
                    mirror.bracketed_paste().into(),
                    &expected["bracketed"],
                );
                check(
                    format!("{label} focus"),
                    mirror.focus_reporting().into(),
                    &expected["focus"],
                );
                check(
                    format!("{label} cursor"),
                    json!([x, y]),
                    &expected["cursor"],
                );
                check(
                    format!("{label} snapshot"),
                    json!({"cols": cols.get(), "rows": rows.get(), "text": mirror.text(None)}),
                    &expected["snapshot"],
                );
                check(
                    format!("{label} last5"),
                    mirror.text(Some(5)).into(),
                    &expected["last5"],
                );
            }
        }
        for (i, (case, expected)) in scenario["transcripts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["transcripts"].as_array().unwrap())
            .enumerate()
        {
            let n = |k: &str| case[k].as_u64().unwrap() as u16;
            check(
                format!("transcript {i}"),
                reconstruct_transcript(case["stream"].as_str().unwrap(), n("cols"), n("rows"))
                    .into(),
                expected,
            );
        }
        for (i, (case, expected)) in scenario["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["bounds"].as_array().unwrap())
            .enumerate()
        {
            let max = case["max"].as_u64().unwrap() as usize;
            check(
                format!("bound {i}"),
                bound_transcript(case["text"].as_str().unwrap(), max).into(),
                expected,
            );
        }
        for (i, (case, expected)) in scenario["sessionTranscripts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(recording["sessionTranscripts"].as_array().unwrap())
            .enumerate()
        {
            let max = case["max"].as_u64().unwrap() as usize;
            check(
                format!("session transcript {i}"),
                json!(bounded_session_transcript(
                    case["raw"].as_str().unwrap(),
                    max
                )),
                expected,
            );
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }
}
