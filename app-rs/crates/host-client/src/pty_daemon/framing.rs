//! The daemon's wire frames (`pty-daemon/src/protocol/framing.ts`):
//! `[u32 BE total][u32 BE json length][JSON][payload]`, where `total` counts everything after
//! itself. PTY bytes ride in the payload, not in the JSON.

use serde_json::Value;
use std::io::{Error, ErrorKind};

type Result<T> = std::result::Result<T, Error>;

macro_rules! bail {
    ($($arg:tt)*) => {
        return Err(Error::new(ErrorKind::InvalidData, format!($($arg)*)))
    };
}

/// A peer that sends more is cut off, so it cannot exhaust memory.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub fn encode(message: &Value, payload: &[u8]) -> Vec<u8> {
    let json = message.to_string().into_bytes();
    let total = 4 + json.len() + payload.len();
    let mut out = Vec::with_capacity(4 + total);
    out.extend_from_slice(&u32::try_from(total).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(&u32::try_from(json.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(payload);
    out
}

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub message: Value,
    /// None when the frame carries only JSON.
    pub payload: Option<Vec<u8>>,
}

/// Bytes in, whole frames out. Fails on a frame too large, too small or malformed.
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
}

fn be(bytes: &[u8]) -> usize {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize
}

impl Decoder {
    pub fn push(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    pub fn drain(&mut self) -> Result<Vec<Frame>> {
        let mut out = Vec::new();
        let mut at = 0;
        while self.buf.len() - at >= 4 {
            let rest = &self.buf[at..];
            let total = be(rest);
            if total > MAX_FRAME_BYTES {
                bail!("frame too large: {total} bytes");
            }
            if total < 4 {
                bail!("frame too small: {total} bytes (need ≥4)");
            }
            if rest.len() < 4 + total {
                break;
            }
            let json_len = be(&rest[4..]);
            if json_len > total - 4 {
                bail!("frame jsonLen {json_len} exceeds frame body {}", total - 4);
            }
            let message = serde_json::from_slice(&rest[8..8 + json_len])?;
            let end = 4 + total;
            let payload = (8 + json_len < end).then(|| rest[8 + json_len..end].to_vec());
            out.push(Frame { message, payload });
            at += end;
        }
        self.buf.drain(..at);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frames_round_trip_split_anywhere() -> Result<()> {
        let mut wire = encode(&json!({"type":"output","id":"a"}), b"\x1b[0mhi\xff");
        wire.extend(encode(&json!({"type":"list"}), &[]));
        for split in 0..wire.len() {
            let mut decoder = Decoder::default();
            decoder.push(&wire[..split]);
            let mut frames = decoder.drain()?;
            decoder.push(&wire[split..]);
            frames.extend(decoder.drain()?);
            assert_eq!(
                frames,
                vec![
                    Frame {
                        message: json!({"type":"output","id":"a"}),
                        payload: Some(b"\x1b[0mhi\xff".to_vec())
                    },
                    Frame {
                        message: json!({"type":"list"}),
                        payload: None
                    },
                ]
            );
        }
        Ok(())
    }

    #[test]
    fn a_bad_header_is_refused() {
        let mut decoder = Decoder::default();
        decoder.push(&u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes());
        assert!(
            decoder
                .drain()
                .unwrap_err()
                .to_string()
                .contains("too large")
        );
        let mut decoder = Decoder::default();
        decoder.push(&[0, 0, 0, 2, 0, 0]);
        assert!(
            decoder
                .drain()
                .unwrap_err()
                .to_string()
                .contains("too small")
        );
        let mut decoder = Decoder::default();
        decoder.push(&[0, 0, 0, 5, 0, 0, 0, 9, b'{']);
        assert!(decoder.drain().unwrap_err().to_string().contains("exceeds"));
    }
}
