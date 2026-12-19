//! Terminal titles from OSC 0, 2 and 9;3 in the raw output (`@organon/shared`'s
//! `terminal-title-scanner.ts`). Only the bounded payload is decoded, so a chunk boundary cannot
//! split a character.

const MAX_OSC_SEQUENCE_BYTES: usize = 4096;
const MAX_TITLE_CHARS: usize = 200;
const ESC: u8 = 0x1b;

#[derive(Default)]
pub struct TitleScan {
    /// Bytes of an OSC sequence that a chunk boundary cut.
    held: Vec<u8>,
}

/// Control characters, U+FFFD and the Braille block (spinner frames) go; at most 200 characters.
pub fn normalize(title: &str) -> Option<String> {
    let kept: String = title
        .chars()
        .filter(|c| {
            let code = u32::from(*c);
            !(code <= 0x1f
                || code == 0x7f
                || (0x80..=0x9f).contains(&code)
                || code == 0xfffd
                || (0x2800..=0x28ff).contains(&code))
        })
        .collect();
    let trimmed = kept.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(MAX_TITLE_CHARS).collect())
}

fn osc_start(input: &[u8], from: usize) -> Option<(usize, usize)> {
    (from..input.len()).find_map(|i| match input[i] {
        0x9d => Some((i, 1)),
        ESC if input.get(i + 1) == Some(&b']') => Some((i, 2)),
        _ => None,
    })
}

fn osc_end(input: &[u8], from: usize) -> Option<(usize, usize)> {
    (from..input.len()).find_map(|i| match input[i] {
        0x07 | 0x9c => Some((i, 1)),
        ESC if input.get(i + 1) == Some(&b'\\') => Some((i, 2)),
        _ => None,
    })
}

/// None: not a title. `Some(None)`: the ConEmu reset.
fn parse(payload: &str) -> Option<Option<String>> {
    let (command, value) = payload.split_once(';')?;
    if command.is_empty() {
        return None;
    }
    match command {
        "0" | "2" => normalize(value).map(Some),
        "9" if value == "3;" => Some(None),
        "9" => normalize(value.strip_prefix("3;")?).map(Some),
        _ => None,
    }
}

impl TitleScan {
    /// The title updates in this chunk, in order; `None` clears the title.
    pub fn scan(&mut self, chunk: &[u8]) -> Vec<Option<String>> {
        let joined;
        let input: &[u8] = if self.held.is_empty() {
            chunk
        } else {
            joined = [std::mem::take(&mut self.held).as_slice(), chunk].concat();
            &joined
        };
        let mut updates = Vec::new();
        let mut from = 0;
        while from < input.len() {
            let Some((start, len)) = osc_start(input, from) else {
                // A trailing ESC may begin an OSC whose `]` comes next.
                if input.last() == Some(&ESC) {
                    self.held = vec![ESC];
                }
                return updates;
            };
            let Some((end, end_len)) = osc_end(input, start + len) else {
                if input.len() - start <= MAX_OSC_SEQUENCE_BYTES {
                    self.held = input[start..].to_vec();
                }
                return updates;
            };
            if let Some(title) = parse(&String::from_utf8_lossy(&input[start + len..end])) {
                updates.push(title);
            }
            from = end + end_len;
        }
        updates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<Option<String>> {
        let mut state = TitleScan::default();
        chunks.iter().flat_map(|c| state.scan(c)).collect()
    }

    #[test]
    fn titles_are_read_in_every_framing_and_across_chunks() {
        let some = |t: &str| Some(t.to_owned());
        assert_eq!(scan(&[b"\x1b]0;one\x07"]), vec![some("one")]);
        assert_eq!(scan(&[b"\x1b]2;two\x1b\\"]), vec![some("two")]);
        assert_eq!(scan(&[b"\x9d2;c1\x9c"]), vec![some("c1")]);
        assert_eq!(
            scan(&[b"\x1b]9;3;tab\x07\x1b]9;3;\x07"]),
            vec![some("tab"), None]
        );
        assert_eq!(scan(&[b"x\x1b", b"]0;sp", b"lit\x07"]), vec![some("split")]);
        let snowman = "\u{2603}".as_bytes();
        assert_eq!(
            scan(&[
                &[b"\x1b]0;a".as_slice(), &snowman[..1]].concat(),
                &[&snowman[1..], b"\x07"].concat()
            ]),
            vec![some("a\u{2603}")]
        );
    }

    #[test]
    fn noise_is_not_a_title() {
        assert!(
            scan(&[b"\x1b]0;\xe2\xa0\x8b\x07"]).is_empty(),
            "a spinner frame alone"
        );
        assert!(scan(&[b"\x1b]7;file:///x\x07"]).is_empty());
        assert!(scan(&[b"\x1b]0;   \x07"]).is_empty());
        assert_eq!(normalize("\u{280b} build \u{1}"), Some("build".into()));
        assert_eq!(normalize(&"x".repeat(300)).map(|t| t.len()), Some(200));
    }
}
