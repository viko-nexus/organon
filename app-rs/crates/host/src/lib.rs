//! Organon Next host: the Rust core that replaces host-service, one part at a time.
//!
//! Spike scope (docs/app-rs/spike-host-service.md): the work host-service does
//! while idle — read workspaces, watch them, sweep their refs, serve them.

pub mod db;
pub mod git;
pub mod github_remote;
pub mod host;
