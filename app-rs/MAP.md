# Organon Next host: port map

What is answered in Rust and what still goes to the original host-service. Plan and rules:
[docs/app-rs/host-port-plan.md](../docs/app-rs/host-port-plan.md). Update this file in the same
commit as each port.

States: `open`, `claimed <session> <date>`, `done <date>` (with its replay result).

## tRPC procedures

| Wave | Router | Rust | State |
|---|---|---|---|
| 0 | `health` | `check` | done 2026-11-22, replay 2/2 |
| 4 | `system.updateStatus` | | moves with the self-updater: its state lives in the original |
| 5 | `host.info` | | moves with the API client: it asks the API for the organization |
| 1d | `config` (reads) | `getConfigContent`, `getConfigFiles` | done 2026-11-23, replay 12/12 |
| 2 | `config.shouldShowSetupCard`, `config.getWorkspaceRunDefinition` | | open: they parse the project config, which moves with the config writes |
| 1a | `workspace` (reads) | `get`, `repositories`, `list` | done 2026-11-22, replay 15/15 |
| 1c | `workspace.gitStatus` | `gitStatus` | done 2026-11-23, replay 7/7 |
| 1b | `filesystem` (reads) | `listDirectory`, `readFile`, `getMetadata`, `statPath`, `browseHost` | done 2026-11-22, replay 44/44 |
| 1d | `filesystem` (search) | `resolveFileReference` | done 2026-11-23, replay 24/24 |
| 1e | `filesystem` (search) | | open: `searchFiles` (VS Code's fuzzy scorer), `searchContent` (ripgrep) |
| 1c | `git` (reads) | `listBranches`, `getBaseBranch`, `listCommits`, `getCommitFiles` | done 2026-11-23, replay 23/23 |
| 1c | `git` (reads, part 2) | `getBranchSyncStatus`, `getDiff` | done 2026-11-23, replay 23/23 |
| 1c | `git` (reads, part 3) | `getDiffBulk`, `readDiffSideFile`, `getDiffPatch` | done 2026-11-23, replay 28/28 |
| 4 | `git.getStatus`, `git.getDiffStatsByWorkspaces` | | move with the event bus: each status read can start a base-ref fetch that ends in a `git:changed` broadcast from the original |
| 1a | `tagFolders` (reads) | `list` | done 2026-11-22, replay 4/4 |
| 4 | `ports.getAll`, `pageWatch.getAll` | | move with the port scanner and page watch: their state lives in the original |
| 5 | `issues.getContent` | | moves with the GitHub and tracker calls |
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
