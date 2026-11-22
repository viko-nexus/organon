# Organon Next host: port map

What is answered in Rust and what still goes to the original host-service. Plan and rules:
[docs/app-rs/host-port-plan.md](../docs/app-rs/host-port-plan.md). Update this file in the same
commit as each port.

States: `open`, `claimed <session> <date>`, `done <date>` (with its replay result).

## tRPC procedures

| Wave | Router | Rust | State |
|---|---|---|---|
| 0 | `health` | `check` | done 2026-11-22, replay 2/2 |
| 1 | `system` | | open |
| 1 | `host` | | open |
| 1 | `config` (reads) | | open |
| 1a | `workspace` (reads) | `get`, `repositories`, `list` | done 2026-11-22, replay 15/15 |
| 1 | `workspace.gitStatus`, `workspaces` (reads) | | open |
| 1 | `filesystem` (reads) | | open |
| 1 | `git` (reads) | | open |
| 1a | `tagFolders` (reads) | `list` | done 2026-11-22, replay 4/4 |
| 1 | `ports`, `issues`, `pageWatch` (reads) | | open |
| 2 | `settings`, `tagFolders`, `panes`, `filesystem`, `workspaces` (writes) | | open |
| 2 | `attachments`, `notifications`, `sessions` | | open |
| 3 | `git` (writes), `workspaceCreation`, `workspaceCleanup`, `project` | | open |
| 5 | `pullRequests`, `github` | | open |
| 6 | `agents`, `agentJobs`, `terminalAgents`, `agentTooling`, `usage`, `linkPreview` | | open |
| ? | `sandbox`, `teleport`, `mobile` | | check reachability first |

## Other routes

| Wave | Route | State |
|---|---|---|
| 0 | every other HTTP route and WebSocket | proxied to the original |
| 4 | `/events`, `/terminal/*`, `/fwd`, `/browser/*` | open |
| 6 | `/chat-v3/*` | open |
| ? | `/desktop/*` (cloud sandboxes only) | check reachability first |
