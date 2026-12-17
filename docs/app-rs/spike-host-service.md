# Spike: host-service in Rust

Status: done 2026-11-22. Decision:
[D-57](../product/decisions.md#d-57--2026-11-22--organon-next-is-an-electron-shell-with-a-rust-core).

Question: is a Rust host much lighter than the Node host-service, for the same work, before we
rebuild the rest?

Code: [`app-rs/crates/host`](https://github.com/viko-nexus/organon/tree/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host)
at `7353a63`. Scripts: [`app-rs/scripts/`](../../app-rs/scripts/).

## What the Rust host does

It covers the work host-service does while nobody is using it:

- Reads the workspaces that are not archived from the host database, opened read-only.
- Reads each workspace's branch, HEAD and upstream:
  [read_workspace_refs](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host/src/git.rs#L148),
  a port of `readWorkspaceRefs`
  ([workspace-refs.ts L143](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/host-service/src/runtime/pull-requests/utils/workspace-refs.ts#L143)).
  It uses the same git commands and a port of `parseGitHubRemote`
  ([github_remote.rs L32](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host/src/github_remote.rs#L32)).
- Sweeps those refs for every non-session workspace, one at a time
  ([host.rs L85](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host/src/host.rs#L85)),
  as the PR runtime does every 5 minutes
  ([pull-requests.ts L69](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/host-service/src/runtime/pull-requests/pull-requests.ts#L69)).
- Watches each worktree and its git dir through FSEvents
  ([host.rs L284](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host/src/host.rs#L284)).
  For a linked worktree the git dir is inside the main repository, so a branch switch there is
  seen too. It keeps host-service's rules
  ([git-watcher.ts L14-L62, L601-L618](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/host-service/src/events/git-watcher.ts#L14-L62)):
  a debounce per workspace, 300 ms restarted by worktree edits and 1 second anchored for
  `.git/`-only changes, and no events for `objects`, `lfs`, `logs` or `FETCH_HEAD`
  ([host.rs L26-L28, L125, L249](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/crates/host/src/host.rs#L249)).
  It sends `git:changed` to WebSocket clients, and `resync` to a client that fell behind.
- Serves `/health`, plus `/workspaces`, `/workspaces/{id}/refs` and `/workspaces/{id}/status`
  behind the same `Authorization: Bearer <secret>` check as `PskHostAuthProvider`. `/events` takes
  the secret as `?token=`, as host-service's WebSocket does
  ([app.ts L480](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/host-service/src/app.ts#L480)).

It does not do: chat, terminals, GitHub PR lookups, database writes, or any tRPC route. The status
route is a summary of `git status`, not Organon's snapshot. It reads the workspace list once at
start; host-service re-reads it every 30 seconds.

## Same behaviour

- 17 tests pass: the `parseGitHubRemote` cases from
  [github-remote.test.ts](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/shared/src/github-remote.test.ts),
  a tracked upstream, an unborn HEAD, the secret check, a file change and a branch switch in a
  linked worktree reaching a WebSocket client, a busy workspace not holding back another, the
  `.git/` filter, and paths through symlinks. Clippy with warnings as errors and rustfmt are
  clean.
- One independent review found 1 bug and 8 risks. All are fixed, except two kept on purpose: the
  `?token=` on `/events` (host-service does the same) and the workspace list read once (a spike
  limit, written above).
- On the owner's 17 live workspaces, `--check-refs` read branch, HEAD and upstream for the 15
  that are not sessions. All 15 match what Organon stored in its database: `{"different":0,
  "same":15}`.

## Memory and CPU

Method:

- [`measure-host.sh`](https://github.com/viko-nexus/organon/blob/7353a637bb7095648facc5d3d87c4206e2a8f88b/app-rs/scripts/measure-host.sh) ran the Rust host beside the running
  Organon host-service for 2 minutes 43 seconds, on the same 17 workspaces. It used a
  read-only copy of the host database.
- It sampled `phys_footprint` with `footprint` every 10 seconds, and sent requests (refs and
  status for every workspace, 20 rounds: 680 requests).
- The Rust host was set harder than Organon on purpose. It watched all 17 workspaces and their
  git dirs; host-service watches only those a window is showing. It swept every 30 seconds
  instead of every 5 minutes.

Run on the final code (`7353a63`, after the review fixes), 2026-11-22 19:02 to 19:05:

| | Rust host | Node host-service |
|---|---|---|
| `phys_footprint`, 16 samples | 4.1 to 4.4 MB | 195 to 211 MB |
| Peak | 4.4 MB | 578 MB (`phys_footprint_peak` since Organon started) |
| Threads | 6 to 7 | 19 to 20 |
| CPU in the window | 0.58 s | 1.24 s |
| Binary | 5.3 MB, release | Inside the Electron app |

An earlier run, on the code before the review fixes (`c571298`) ten minutes before, gave 4.2 to
4.5 MB for the Rust host and 239 to 267 MB for host-service. host-service moves by tens of MB
between runs; the Rust host stays within a few hundred KB.

The two did not do the same amount of work. host-service was also running one chat with its
agent adapter, the PR runtime with GitHub calls, terminals and events for the open windows. So
the table compares the idle slice the spike rebuilt with all of host-service; it does not show
what a full Rust host will use.

`footprint` on host-service shows where its memory is: 182 MB and 57 MB under two app-specific
VM tags, and 1.5 MB in malloc. That is almost all the JavaScript heap and its allocator; which tag
is which was not checked.

## What stays in TypeScript, measured

Agents stay in a TypeScript process (D-56). Its floor, measured with
[`ts-floor.cjs`](../../app-rs/scripts/ts-floor.cjs) on Organon's own runtime
(`ELECTRON_RUN_AS_NODE`):

| Process | `phys_footprint` |
|---|---|
| Runtime alone, idle | 13 MB |
| With `@anthropic-ai/claude-agent-sdk` and `@agentclientprotocol/sdk` loaded | 41 MB |

That floor has no chat open and does not load `chat-runtime` itself. The agent processes
(`claude`, the ACP adapter) are separate and stay the same in Organon Next.

## What this means

- The slice that moved is 45 to 60 times lighter in Rust than all of host-service, and the Rust
  host's peak stayed flat while host-service has peaked at 578 MB.
- What the full Rust host will use is not measured. An estimate, under these assumptions:
  - the full Rust host stays under about 50 MB;
  - the agents' TypeScript process uses 41 to 100 MB once a chat is open (the floor above, plus
    room for chat state).

  Under those, the pair would use about 50 to 150 MB where host-service uses 195 to 267 MB today,
  peaking at 578 MB. Each step below re-measures this.
- Stable: the spike's memory moved by 0.2 MB over the window and its peak stayed at 4.4 MB. A
  garbage-collected heap of hundreds of MB is what reaches the 578 MB peak.

## Next

1. Port the rest of host-service route by route, each checked against recordings of Organon's
   answers, re-measuring after each part.
2. The agents' TypeScript process, driven by the Rust host, measured with a chat open.
3. The thin Electron shell for Organon Next, with its own ids (D-57).
