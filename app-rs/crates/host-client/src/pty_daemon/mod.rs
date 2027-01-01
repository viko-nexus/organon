//! What the host and the CLI both need of the pty daemon: its wire frames, its manifest and its
//! hello. The rest of the daemon lives in the host.

pub mod framing;
pub mod manifest;
pub mod probe;

/// The only protocol the daemon speaks (`CURRENT_PROTOCOL_VERSION`).
pub const PROTOCOL: u64 = 2;
