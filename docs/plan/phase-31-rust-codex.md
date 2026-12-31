# Phase 31 · Codex through `codex app-server`

**Status: planned (D-132). Starts after 2027-01-21, when the Codex quota returns for live checks.
Survey again at the start; the step list below is a draft.**

Survey 2027-01-01 (main `b1eec183f1`): Codex chats run the Node translator
`@agentclientprotocol/codex-acp` 2.1.0, which itself runs `codex app-server`; the host speaks ACP
to it over stdio (`native_chat.rs`, `acp_stdio.rs`). Installed Codex: 0.171.0; floor 0.160.0. The
model list is a hard-coded copy of `model/list` from 0.169.0.

Smallest cut: a Rust ACP agent (`organon-next-host codex-acp`) that drives `codex app-server`, so
`native_chat` does not change. Draft steps: version range and schema check; app-server client with
recorded fixtures; initialize, new, prompt, cancel; approvals and modes; resume, fork, list; model
list and config; usage, plan, steering, errors; switch behind a flag, then default, then drop
codex-acp.

Risks: the schema changes between Codex releases; stored codex-acp session ids must resume;
an approval mismatch could grant more access.
