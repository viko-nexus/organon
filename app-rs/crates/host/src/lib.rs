//! Organon Next host: the Rust core that replaces host-service, one procedure at a time.
//!
//! `front_door` owns the host port: procedures in `procedures` are answered here, the rest go
//! to the original host-service behind it. `record` checks both answer the same, and `effects`
//! that both change the same rows, files and events.

pub mod acp_stdio;
pub mod automations_import;
pub mod bridge;
mod chat_db;
pub mod chat_journal;
pub mod chat_prune;
mod chat_reads;
mod chat_report;
mod checkpoints;
pub mod db;
mod default_accounts;
mod file_events;
mod file_watch;
mod forms;
pub mod front_door;
pub mod fuzzy;
pub mod git;
pub mod git_binary;
pub mod git_env;
mod git_watcher;
pub mod github_remote;
pub mod host_manifest;
pub mod js;
mod memory;
pub mod migrate;
mod native_chat;
pub use native_chat::{NativeAgent, Translator};
pub mod node_path;
pub mod ports;
pub mod procedures;
pub mod project_config;
pub mod pty_daemon;
pub mod pull_request_runtime;
pub mod terminal;
pub mod terminal_agents;
pub mod terminal_api;
pub mod terminal_layer;
pub mod trpc;
pub mod turn_failure;
mod usage_limit;
