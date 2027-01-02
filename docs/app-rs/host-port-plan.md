# Porting host-service to Rust

> **Since phase 13 R6:** the `record` and `replay` commands, `app-rs/cases/` and the recording
> scripts (`replay-waves.sh`, `run-original-host.sh`, `prepare-recording.sh`,
> `make-git-fixture.sh`, `fake-github-api.py`) are deleted: they compared the Rust host with
> host-service, which no longer runs. Links to them below point at files that are gone.

Status: wave 0 and wave 1 (1a to 1e) done 2026-11-23: every read the front door can answer without
the original's state. Wave 2 (local writes) started: its ground, 2-0, and all of 2a (the settings
row, the agent configs, the roles and their Claude files), done 2026-11-23. Decision:
[D-58](../product/decisions.md#d-58--2026-11-22--host-service-moves-to-rust-behind-a-front-door).
Progress per procedure: [app-rs/MAP.md](../../app-rs/MAP.md).

## What host-service is

Counted in `app/packages/host-service/src` at
[`95f4f35`](https://github.com/viko-nexus/organon/tree/95f4f3553acc79875b3b7a1105cab269cbe6bba3/app/packages/host-service/src)
with grep, so the numbers are close, not exact:

- 33 tRPC routers with about 140 queries, 200 mutations and 1 subscription
  ([router.ts](https://github.com/viko-nexus/organon/blob/95f4f3553acc79875b3b7a1105cab269cbe6bba3/app/packages/host-service/src/trpc/router/router.ts)).
  The largest are `usage` (7,027 lines), `workspace-creation` (6,868) and `git` (4,107).
- WebSocket routes: `/events`, `/terminal/*`, `/chat-v3/*`, `/browser/*`, `/fwd` (removed 2026-12-24, D-114), and
  `/desktop/*`, which serves cloud sandboxes only
  ([app.ts L487-L492](https://github.com/viko-nexus/organon/blob/95f4f3553acc79875b3b7a1105cab269cbe6bba3/app/packages/host-service/src/app.ts#L487-L492)).
- Runtime behind the routes: the git watcher, the PR runtime, the filesystem manager, a worker
  pool, the pty daemon, and the chat runtime.

The UI calls it with tRPC 11.16 `httpBatchStreamLink`, superjson, and every call sent as POST
([hostServiceLinks.ts L71-L89](https://github.com/viko-nexus/organon/blob/95f4f3553acc79875b3b7a1105cab269cbe6bba3/app/packages/workspace-client/src/lib/hostServiceLinks/hostServiceLinks.ts#L71-L89)).
The answer is a JSONL stream: one head line, then one line per settled chunk
([resolveResponse.ts](https://github.com/trpc/trpc/blob/v11.16.0/packages/server/src/unstable-core-do-not-import/http/resolveResponse.ts),
`jsonlStreamProducer` in
[jsonl.ts](https://github.com/trpc/trpc/blob/v11.16.0/packages/server/src/unstable-core-do-not-import/stream/jsonl.ts)).

## How: a front door

The Rust host owns the host port from the start
([front_door.rs](https://github.com/viko-nexus/organon/blob/4973574c0a759ff9dab318dc3e357b639bcef70f/app-rs/crates/host/src/front_door.rs)).

- A tRPC batch is split. Procedures ported to Rust are answered in Rust. The rest go to the
  original host-service as one sub-batch, and its stream is renumbered into ours
  ([Renumber](https://github.com/viko-nexus/organon/blob/4973574c0a759ff9dab318dc3e357b639bcef70f/app-rs/crates/host/src/trpc.rs#L218)),
  so the UI still reads one stream in its own protocol.
- Every other HTTP request and every WebSocket goes to the original as it is.
- `/next/stats` counts the calls answered in Rust and by the original. The share answered by
  the original is the fallback rate. It only goes down, wave by wave, and reaches zero at the
  end.
- The original runs behind the front door with the same secret. Until Organon Next has its own
  shell, the front door is pointed at it with `ORGANON_NEXT_UPSTREAM`.

## Proof of "the same"

The owner's bar: the same tRPC output once random ids, timestamps and durations are
normalized, and exactly the same error messages and codes.

- **Record.** `organon-next-host record` sends each call in a call file to the original twice,
  decodes the stream, and writes a case: the input, the outcome (value and superjson meta, or
  error shape and meta), and the JSON pointers that differed between the two runs.
- **The original.** Recordings come from the installed Organon's own host-service bundle, run
  the way Organon runs it but isolated
  ([run-original-host.sh](https://github.com/viko-nexus/organon/blob/4973574c0a759ff9dab318dc3e357b639bcef70f/app-rs/scripts/run-original-host.sh)):
  a scratch `HOME`, so the agent hooks it writes at start do not touch the real `~/.claude`; a
  read-only copy of the host database; and an API URL on a closed port. Calls that change
  something run against scratch git repositories only.
- **Setup.** [prepare-recording.sh](../../app-rs/scripts/prepare-recording.sh) copies the host
  database read-only, seeds the copy with tags, tag folders and an archived workspace, builds a
  filesystem fixture, and prints the environment the call files name (`${WORKSPACE_ID}`,
  `${FIXTURE}`, ...). Recorded cases stay on the machine: they hold its workspaces, and they go
  stale as soon as the original writes to its database. Only the calls are committed.
- **Replay.** `organon-next-host replay` sends the same calls to a target and compares. A pointer
  is skipped only if it is in the case's noise list or in `cases/normalize.json`, each with a
  reason. Replaying against the original itself must match every case before it counts.
- **Bun cannot run it.** `better-sqlite3` does not load in Bun ("not yet supported in Bun"), so
  host-service runs only on Electron's Node (`ELECTRON_RUN_AS_NODE`), as Organon runs it.

## Waves

Each wave ends with the tests, a replay that matches every case, memory measured again, and a
report to the owner before the next wave starts.

| Wave | What | Why this order |
|---|---|---|
| 0 | tRPC stream codec, front door, record and replay, `health.check` | The ground every later wave stands on. **Done.** |
| 1 | Read-only queries with no side effects: `health`, `system`, `host`, `config`, `workspace` and `workspaces` reads, `filesystem` reads, `git` reads, `ports`, `issues`, `tagFolders` and `pageWatch` reads | Recorded and replayed without changing anything. **Done** (1a to 1e); the reads that need the original's state moved to waves 2, 4 and 5 ([MAP.md](../../app-rs/MAP.md)). |
| 2 | Local writes: `settings`, `config`, `filesystem` writes, `attachments` | Writes to the database and files only; recorded against copies. **Done** 2026-11-23 to 11-24 ([below](#wave-2-local-writes)): 2-0 to 2d; the writes that send events or need terminals, agents or the cloud moved to waves 3 to 6. Waves 3 to 6 and retiring host-service: [phase 13](../plan/phase-13-rust-host-cleanup.md). |
| 3 | Git writes and workspaces: stage, commit, push, checkout, `workspaceCreation`, `workspaceCleanup`, `project` | Writes to repositories; recorded against scratch repositories. |
| 4 | Live parts: `/events`, terminals and the pty daemon, the `ports` subscription, `/fwd`, the browser bridge | Streams and processes; needs the runtime from waves 1 to 3. |
| 5 | GitHub and pull requests: `pullRequests`, `github`, the PR runtime | Calls `gh` and GitHub; recorded with care for rate limits. |
| 6 | Agents: `/chat-v3`, `agents`, `sessions`, `agentJobs`, `terminalAgents`, `agentTooling`, `usage` | The agent runtime moves to Rust (D-95, phase 20; was D-56); only the npm ACP translators stay Node. |

**Checked before porting, owner decides:** `sandbox`, `teleport`, `mobile` and `/desktop`. They
are ported only if Organon's UI reaches them; anything unreachable is listed with evidence and
left out only with the owner's yes.

## Wave 0 results

- 35 tests pass; clippy with warnings as errors and rustfmt are clean.
- The stream writer and reader are checked against a stream recorded from Organon 2.0.9: three
  calls, one of them an error. Async iterables, a UTF-8 character split across network chunks,
  and an original that fails or ends early have their own tests.
- `health.check` in Rust reports the original's version, read from it every 30 seconds: the
  desktop waits for that version to equal the one it installed
  ([useHostServiceUpdate.utils.ts L13-L17](https://github.com/viko-nexus/organon/blob/95f4f3553acc79875b3b7a1105cab269cbe6bba3/app/apps/desktop/src/renderer/hooks/host-service/useHostServiceUpdate/useHostServiceUpdate.utils.ts#L13-L17)).
  Until the version is known, or while the original restarts, `health.check` goes to the
  original.
- 5 cases recorded from the original: `health.check` with and without the secret,
  `system.updateStatus` with and without the secret (the second is `UNAUTHORIZED`), and an
  unknown procedure (`NOT_FOUND`). Each case keeps the HTTP status and content type. Replayed
  against the original: 5 of 5. Replayed against the front door: 5 of 5, with `health.check`
  answered in Rust and the rest by the original. Only `pid` is skipped, because no caller reads it.
- `/events` through the front door opens with `101 Switching Protocols`, as on the original,
  and a wrong token gets `401`.
- Memory, `phys_footprint`: the front door used 2.5 MB at start and 3.0 MB after 200 mixed
  batches. The isolated original, with no window open and no chat, used 75 to 102 MB across
  runs.
- One independent review found 2 bugs (the version, and UTF-8 split across chunks) and 8 risks.
  All are fixed.

## Wave 1a results

Wave 1 is large (about 35 queries), so it lands in parts. 1a is the database reads:
`workspace.get`, `workspace.repositories`, `workspace.list` and `tagFolders.list`
([procedures](https://github.com/viko-nexus/organon/tree/dd1f778de068b99a2a7324bd55c04566e6271b68/app-rs/crates/host/src/procedures)).

- 19 cases recorded from the original, on a copy of the host database with tags, tag folders and
  an archived workspace added for the test: rows that exist and do not, input the original
  rejects, `includeArchived`, tags and folders as seen by no user, `user-1` and `  user-2  `,
  and calls without the secret. Replayed against the original and against the front door:
  19 of 19 both times, together with wave 0's 5 of 5.
- Rust answers 14 of the 19 itself. The other 5 go to the original on purpose: 3 with input
  Rust does not validate itself (the original's validation error is the answer) and 2 without
  the secret (the original's `UNAUTHORIZED` is the answer).
- Things JavaScript does that Rust had to copy, each with a test: `Date#toISOString` for the
  superjson dates in `workspace.list`; `localeCompare` (ICU root collation, the same order Node
  and Electron print) for tag folders; Node's `path.basename`; `String#trim`; the machine id
  (`HOST_CLIENT_ID`, or the HMAC of the IOPlatformUUID, checked against Node's HMAC).
- The front door reads the host database read-only, the same file the original writes. Worktree
  checks run off the async threads.
- Memory: the front door used 4.0 MB after the runs.
- Known limits, accepted: `localeCompare` follows the ICU root order, which is what Node gives
  in the `en-US` locale the host runs in; a `.git` pointer containing U+2028 would be read
  differently.
- One independent review: no bug, 4 risks fixed (Node's `basename` for `.` and `..`, JavaScript's
  `trim` set, worktree checks off the async threads, a panicking procedure still answering), and
  1 point kept with evidence: errors carry no `stack` field, as the recorded production errors
  show.

## Wave 1b results

`filesystem.listDirectory`, `readFile`, `getMetadata`, `statPath` and `browseHost`
([filesystem.rs](https://github.com/viko-nexus/organon/blob/8e61e9050fceda65e5e96ad1bc38facc70662b01/app-rs/crates/host/src/procedures/filesystem.rs)).

- Rust rebuilds only the answers. Every error, and every input it does not check itself (another
  encoding than UTF-8, a negative `maxBytes`, a relative path), goes to the original, so Node's
  own messages, errno text included, reach the client.
- 44 cases on a fixture with names that sort differently in ICU than in bytes, invalid UTF-8, a
  byte-order mark, binary data, symlinks to a directory, a file and nowhere, offsets and limits
  around the file's size, `~` paths, and paths that are missing or are files. Replayed against
  the original and the front door: 44 of 44. Rust answered 31; the original answered the 13
  errors and unchecked inputs.
- Recorded from scratch with `prepare-recording.sh` on a fresh copy, all waves together: 68 of 68
  against the original and against the front door.
- Node's `path.posix` (`normalize`, `join`, `resolve`, `dirname`) is rebuilt in
  [node_path.rs](https://github.com/viko-nexus/organon/blob/8e61e9050fceda65e5e96ad1bc38facc70662b01/app-rs/crates/host/src/node_path.rs),
  with the stat numbers: `mtimeMs` is `sec * 1e3 + nsec / 1e6`, and Node builds dates from the
  *rounded* milliseconds (a file at `…560.5903` ms shows `.561Z`). Expected values in the tests
  are what Electron printed.
- Query limits: fixed after 1b. Rust procedures built on `queryProcedure` now stop at the same
  limit and answer `TIMEOUT` with the same message ("`<path>` timed out after `<n>`ms").
- Five wave 1 procedures read state that lives inside the original's process, so they move with
  that part instead: `system.updateStatus` (the self-updater), `ports.getAll` and
  `pageWatch.getAll` (the port scanner and page watch, wave 4), and `host.info` and
  `issues.getContent` (API and GitHub calls, wave 5). [MAP.md](../../app-rs/MAP.md) says where
  each one went.
- Memory: the front door used 4.5 MB after all runs.
- No independent review this time: the replay covers the new paths, and the rules allow at most
  one review per task.

## Before 1c: two fixes

- **Query limits** as host-service has them: `meta.timeoutMs`, 5 seconds by default, with
  `timeoutMiddleware`'s `TIMEOUT` error and message.
- **Database connections** reused: one read-only connection per worker thread instead of one per
  call. In WAL mode each read still sees what the original last committed.

## Wave 1c, first part

`workspace.gitStatus`, `git.listBranches`, `git.getBaseBranch`, `git.listCommits` and
`git.getCommitFiles`
([git.rs](https://github.com/viko-nexus/organon/blob/f003722820487c3e5952554a4f638e117ba1a0ac/app-rs/crates/host/src/procedures/git.rs)).

- git runs with host-service's arguments and environment (`LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`).
  Where host-service swallows a git failure (an empty list), Rust does the same; where it lets
  one escape, the call goes to the original. simple-git's `status()` parser and git-helpers'
  `--name-status -z` and `--numstat -z` parsers are rebuilt.
- [make-git-fixture.sh](../../app-rs/scripts/make-git-fixture.sh) builds the repositories the
  cases need: staged, unstaged, renamed and untracked files, a non-ASCII name, a merge
  conflict, no commits yet, a detached HEAD, a missing worktree, an origin with `origin/HEAD`, a
  configured base branch, and a commit subject with a tab.
- 30 new cases. All four waves, recorded fresh: 98 of 98 against the original and against the
  front door. Rust answered 71 of them.
- Speed on the largest workspace (8,303 files), 30 calls each, median:

  | Procedure | Original | Rust |
  |---|---|---|
  | `workspace.gitStatus` | 96 ms | 94 ms |
  | `git.listCommits` | 125 ms | 103 ms |
  | `git.listBranches` | 30 ms | 27 ms |
  | `git.getBaseBranch` | 49 ms | 50 ms |

  The time is git's; Rust adds nothing measurable. The front door used 4.5 MB.
- **A bug found while measuring, fixed:** a batch whose body was sent as a form
  (`application/x-www-form-urlencoded`) was answered in Rust, while tRPC answers
  `UNSUPPORTED_MEDIA_TYPE`. Rust now answers only JSON batches, as tRPC reads them; the rest go
  to the original. The UI always sends JSON, so it was never hit in use.
- Left for the second part of 1c: `git.getStatus` (the status snapshot, with host-service's
  cache and partial updates), `getDiffStatsByWorkspaces`, and the diff reads.

## Wave 1c, second part

`git.getBranchSyncStatus` and `git.getDiff`
([git.rs](https://github.com/viko-nexus/organon/blob/6e2e20cd6cc1f3de6e9c4c96cb142bb8d40fd381/app-rs/crates/host/src/procedures/git.rs)).

- `getBranchSyncStatus`: upstream, ahead and behind counts, remotes, uncommitted changes, default
  branch. The fixture gained a branch that tracks origin, one commit ahead and one behind.
- `getDiff`: the old and new contents of one file for `against-base`, `staged`, `unstaged` and
  `commit`, read with `git show` as `loadFileDiffContent` does. It keeps host-service's quirk
  that an empty `fromHash` is used as is (`??`), while `getCommitFiles` falls back to the
  parent for it (`?:`).
- 23 new cases, including binary content, a non-ASCII name, a merge conflict, unsafe paths and a
  missing commit hash. All five waves, recorded fresh: 121 of 121 against the original and
  against the front door. Rust answered 88 of them.
- Speed on the 8,303-file workspace, median of 20: `getBranchSyncStatus` 209 ms original,
  191 ms Rust; `getDiff` 143 ms original, 146 ms Rust.
- **`git.getStatus` and `getDiffStatsByWorkspaces` move to wave 4**, with the event bus. A status
  read can start a background fetch of the base branch
  ([git.ts L199](https://github.com/viko-nexus/organon/blob/691098ba8175f3fab351f4438306603b53e09352/app/packages/host-service/src/trpc/router/git/git.ts#L199)), and when that fetch lands the original invalidates its cache and
  broadcasts `git:changed` on its own event bus ([L217](https://github.com/viko-nexus/organon/blob/691098ba8175f3fab351f4438306603b53e09352/app/packages/host-service/src/trpc/router/git/git.ts#L217)), which the UI listens to.
  Rust cannot broadcast on the original's bus, so answering the status here would drop that
  refresh. Both procedures share the same snapshot ([L340](https://github.com/viko-nexus/organon/blob/691098ba8175f3fab351f4438306603b53e09352/app/packages/host-service/src/trpc/router/git/git.ts#L340), [L387](https://github.com/viko-nexus/organon/blob/691098ba8175f3fab351f4438306603b53e09352/app/packages/host-service/src/trpc/router/git/git.ts#L387)).
- Left for part 3: `readDiffSideFile`, `getDiffBulk` and `getDiffPatch`.

## Wave 1c, third part

`git.getDiffBulk`, `git.readDiffSideFile` and `git.getDiffPatch`
([git.rs](https://github.com/viko-nexus/organon/blob/1021eba6d9acb369a8d493832cae55bd5ab934f5/app-rs/crates/host/src/procedures/git.rs)).

- `getDiffBulk` reads many files' old and new contents with the refs resolved once, 8 at a time,
  in the order asked. `readDiffSideFile` reads one side as bytes, with the 10 MB limit and
  `maxBytes`. `getDiffPatch` builds the patch with host-service's `git -c` settings, diff
  options and one `--no-index` patch per untracked file.
- A patch past 32 MB goes to the original: host-service cuts it at a file boundary at a point
  that depends on how its pipe chunked git's output, which Rust cannot reproduce byte for byte.
- 28 new cases, including a commit's deleted side, a size limit hit, a merge conflict's combined
  diff, a missing base branch and unsafe paths. All six waves, recorded fresh: 149 of 149
  against the original and against the front door. Rust answered 108 of them.
- `resolveUpstream` reads its two config values at once (`Promise.all`); Rust read them one
  after the other and now does both at once too. On the 8,303-file workspace, median of 20:
  `listCommits` 132 ms original, 78 ms Rust; `getDiffPatch` 96 ms original, 108 ms Rust. The
  cause of that gap was found after 1d (see "git through the shim").

## Wave 1d

`config.getConfigContent`, `config.getConfigFiles` and `filesystem.resolveFileReference`
([config.rs](https://github.com/viko-nexus/organon/blob/15e45e3b37f7b0e68fab5859e7ea8ea55e25d0cc/app-rs/crates/host/src/procedures/config.rs),
[filesystem.rs](https://github.com/viko-nexus/organon/blob/15e45e3b37f7b0e68fab5859e7ea8ea55e25d0cc/app-rs/crates/host/src/procedures/filesystem.rs)).

- The config reads return the project's `.organon/config.toml`, `config.local.toml` and legacy
  `config.json` as they are on disk. `shouldShowSetupCard` and `getWorkspaceRunDefinition` parse
  the project config, so they move with the config writes in wave 2, where that parser is needed
  anyway.
- `resolveFileReference` picks a file from workspace-fs's search index, rebuilt in Rust: files
  under the root, with dot-named entries, symlinks, the ignored folders (`node_modules`, `dist`,
  `build`, ...) and `*.tsbuildinfo` left out. Two cases go to the original: a root that is not a
  git repository (fast-glob then stops at a depth Rust does not copy) and an index past 200,000
  files (the original keeps the first 200,000 in fast-glob's walk order).
- 36 new cases: duplicate names with ties broken by length and ICU order, preferred paths, paths
  inside and outside the root, `~/`, backslashes, ignored folders, a symlink, and projects with
  TOML, JSON or no config, deleted, unknown, or not a UUID. All seven waves, recorded fresh:
  185 of 185 against the original and against the front door. Rust answered 136.
- Left for 1e: `searchFiles` (VS Code's fuzzy scorer, ported score for score) and
  `searchContent` (ripgrep).

## git through the shim

Why `getDiffPatch` was about 10 ms slower in Rust: on macOS `/usr/bin/git` is a shim that asks
`xcrun` for the developer tools' git on every call. On this Mac one `git symbolic-ref` took
26.6 ms through the shim and 9.3 ms run directly (10 runs each), so every git call pays about
17 ms. Both hosts paid it; Rust also ran its two upstream config reads one after the other.

The Rust host now looks up, once, the git the shim would run (`xcrun --find git`) and runs it
directly when `PATH` leads to the shim
([git_binary.rs](https://github.com/viko-nexus/organon/blob/af99b8d2a91e66e9f8d8af4be4a3eb904eaf35f6/app-rs/crates/host/src/git_binary.rs)).
It is the same binary, so the output is the same: all seven waves still replay 185 of 185.

On the 8,303-file workspace, median of 20:

| Procedure | Original | Rust |
|---|---|---|
| `git.getDiffPatch` | 98 ms | 29 ms |
| `git.listCommits` | 125 ms | 20 ms |
| `git.getBaseBranch` | 46 ms | 13 ms |
| `git.listBranches` | 29 ms | 11 ms |
| `git.getBranchSyncStatus` | 184 ms | 98 ms |
| `workspace.gitStatus` | 95 ms | 75 ms |

Organon itself paid the same shim cost on every git call. The owner asked for the same change
there: [#91](https://github.com/viko-nexus/organon/pull/91).

Its review found what the first version missed: the shim also changes git's environment. Through
the shim, git and everything it starts (hooks, filters, aliases, credential helpers) see
`SDKROOT`, `CPATH`, `LIBRARY_PATH` and `MANPATH`; run directly, they do not. Both hosts now copy
that environment
([git_binary.rs](https://github.com/viko-nexus/organon/blob/e9ded1148c0f582f7d17822dbd0b40f738c02a11/app-rs/crates/host/src/git_binary.rs),
[git-binary.ts](https://github.com/viko-nexus/organon/blob/31f8998e746f834dfeb9561370c80f40823f3fea/app/packages/host-service/src/runtime/git/git-binary.ts)):

- Once, they run an alias that prints git's environment (`!/usr/bin/env -0`) through the shim and
  directly, and add what differs to every direct call.
- Plain `git` stays when the two runs cannot be made the same: the shim writes a warning, or it
  drops a variable.
- Plain `git` also stays when the developer tools are missing. `xcode-select -p` is asked before
  `xcrun`, so Apple's install prompt cannot open.
- Plain `git` also stays when an empty or relative `PATH` entry comes first: spawn resolves those
  in the child's working directory.
- Plain `git` also stays when xcrun logging is on, since xcrun then writes to git's stderr.
- The answer is checked against the active developer directory every minute.

Organon with #91, installed 2026-11-23: same workspace, old bundle against new, both isolated on
the same database copy. Medians of three alternating rounds of 15
([PR comment](https://github.com/viko-nexus/organon/pull/91#issuecomment-7083726744)):

| Procedure | Before | After |
|---|---|---|
| `git.getDiffPatch` | 98 ms | 30 ms |
| `git.listCommits` | 126 ms | 73 ms |
| `git.getBranchSyncStatus` | 190 ms | 105 ms |
| `git.getBaseBranch` | 100 ms | 67 ms |
| `git.listBranches` | 27 ms | 11 ms |
| `workspace.gitStatus` | 93 ms | 77 ms |


## Wave 1e

`filesystem.searchFiles` and `filesystem.searchContent`
([search.rs](https://github.com/viko-nexus/organon/blob/e9ded1148c0f582f7d17822dbd0b40f738c02a11/app-rs/crates/host/src/procedures/search.rs),
[fuzzy.rs](https://github.com/viko-nexus/organon/blob/e9ded1148c0f582f7d17822dbd0b40f738c02a11/app-rs/crates/host/src/fuzzy.rs)).

- `searchFiles` ranks the search index from 1d with VS Code's fuzzy scorer, ported score for
  score. A generator runs the TypeScript scorer over 419 paths (this repo's files plus made-up
  ones with Unicode and punctuation) and writes what it answers: 3,000 `scoreFuzzy` cases,
  93,018 item scores, 222 full sorted orders, `prepareQuery`, `toLowerCase` and `localeCompare`
  orders ([fuzzy-vectors.ts](https://github.com/viko-nexus/organon/blob/e9ded1148c0f582f7d17822dbd0b40f738c02a11/app-rs/scripts/fuzzy-vectors.ts)). The Rust port matches every one of
  them ([tests/fuzzy.rs](https://github.com/viko-nexus/organon/blob/e9ded1148c0f582f7d17822dbd0b40f738c02a11/app-rs/crates/host/tests/fuzzy.rs)).
- Path filters follow search.ts's `globToRegExp` with JavaScript's regex rules: `.` stops at the
  four JavaScript line terminators, and `?` matches one UTF-16 unit.
- `searchContent` runs ripgrep with the original's arguments, reads its JSON the same way and
  ranks by `scoreFuzzy`. Columns stay ripgrep's byte offsets plus one, as in the original.
  Previews are cut at 157 UTF-16 units.
- Calls go to the original where Rust cannot be sure to match it:
  - Two files whose name and folder run together the same (`src/foo`, `rc/foos`). The original's
    scorer cache keys on that text, so they share the score of whichever it scored first, in an
    index order Rust does not copy.
  - A `?` pattern over a path with a character beyond U+FFFF. JavaScript can match `??` against
    such a character.
  - A comparator that is not a total order, where Rust's sort panics and V8's carries on.
  - Two files the comparator cannot tell apart (`app/README.md`, `lib/readme.md` for `.md`)
    inside the answer or at its edge. They keep index order, and Rust's walk is not fast-glob's.
  - A file or folder name with a backslash. The original turns it into a folder separator
    (`foo\bar.ts` becomes `bar.ts` in `foo`). This also applies to `resolveFileReference`.
  - A root that does not resolve to an absolute path.
  - A preview cut through a surrogate pair.
  - Ripgrep failing to start, exiting with an error or printing more than 10 MB. The original
    then scans the files itself.
  - A root that is not a git repository.
- Ripgrep searches folders on several threads, so its match order varies between runs. The
  recording gives it one thread through `RIPGREP_CONFIG_PATH`. Both hosts read that file, so they
  still run ripgrep the same way.
- 83 new cases:
  - queries with paths, backslashes, Unicode and astral names;
  - hidden and ignored files, include and exclude patterns with `!`, `?` and empty entries;
  - limits of 0, negative, fractional and above 500;
  - case-sensitive and case-insensitive matches, a leading `-`;
  - CRLF, long and indented lines, binary and oversized files;
  - projects deleted or unknown, and invalid input;
  - names that differ only in case, and a backslash in a name.

  All eight waves, recorded fresh: 268 of 268 against the original and against the front door.
  Rust answered 62 of the 83 wave 1e calls. The other 21 are invalid input, an unknown or
  missing root, the astral `?` case, the case tie and the backslash name.
- On the 8,303-file workspace, release build, median of 15:

  | Call | Original | Rust |
  |---|---|---|
  | `searchFiles` `index` | 77 ms | 82 ms |
  | `searchFiles` `src/comp butt` | 79 ms | 67 ms |
  | `searchContent` `useState` | 332 ms | 331 ms |
  | `searchContent` `export default`, limit 50 | 448 ms | 341 ms |

  The original keeps its index in a cache, patched by the file watcher. Rust walks the tree on
  every call and is still level. The cache moves with the watcher in wave 4.
- One known difference until then. The original's cached index lives up to 30 minutes, kept
  current only by watcher events. When the watcher misses an event, the original searches a stale
  list and Rust searches the disk. With the watcher working, the two lists are the same. The
  replays above show this.
- From the review:
  - the git lookup no longer runs inside the first git call: it runs on a thread of its own, plain
    git is used until it finishes, and each step is killed after 5 s, as in Organon's
    `git-binary.ts`;
  - a failed thread start no longer stops later rechecks
  ([e065500d7](https://github.com/viko-nexus/organon/commit/e065500d75d80379c7198993c6cc3c603e3681db)).

## Wave 2: local writes

### What the survey found (2026-11-23)

The wave 2 routers hold about 81 procedures. Each was traced for the tables and files it
writes, the events it sends, the network it calls and the state it keeps in memory:

| Class | Procedures | Where they go |
|---|---|---|
| A: database and local files only | about 41: `settings` (26), `config` (4), `filesystem` writes (8), `attachments` upload, read and delete (3) | 2a to 2d below |
| B: send an event | `tagFolders.upsert` and `delete` (`tag-folders:changed`), `workspace.update` (`workspace:changed`) | wave 4, with `/events` |
| C: terminals, agents, the desktop bridge, the cloud or `gh` | about 37: `panes` (12), `workspaces` (7), `sessions` (12), `notifications` (2), `workspace.delete`, `attachments.importFromCloud` and `materializeIntoWorkspace` (both since removed, D-80 step 3 and D-112), `settings.branchPrefix.gitInfo` | waves 3 to 6 ([MAP.md](../../app-rs/MAP.md)) |

What shapes the port:

- No settings cache: every call reads SQLite, so a row Rust commits is what the original reads
  next (WAL).
- Some queries write: `settings.agentConfigs.list` and `settings.roles.list` seed and adopt rows,
  `settings.worktreeLocation.get` inserts the settings row when it is missing, and
  `attachments.read` moves `lastUsedAt`. Rust makes the same writes.
- Ids come from `randomUUID()`
  ([agent-configs.ts L434](https://github.com/viko-nexus/organon/blob/3ddf3cd9c4ae55043f049dea4a23eaaa23438a72/app/packages/host-service/src/trpc/router/settings/agent-configs.ts#L434))
  and times from `Date.now()`
  ([schema.ts L34](https://github.com/viko-nexus/organon/blob/3ddf3cd9c4ae55043f049dea4a23eaaa23438a72/app/packages/host-service/src/db/schema.ts#L34)) in the application, not
  from SQLite.
- Some output must match to the byte: `JSON.stringify(_, null, 2)` config files, role files, and
  the `${mtimeMs}:${size}` file revision.
- `filesystem.writeFile` with `ifMatch` takes a lock that holds across processes: a folder under
  `os.tmpdir()/organon-workspace-fs-locks/`
  ([fs.ts L282-L293](https://github.com/viko-nexus/organon/blob/3ddf3cd9c4ae55043f049dea4a23eaaa23438a72/app/packages/workspace-fs/src/fs.ts#L282-L293)). Rust takes the same
  folder, so the two hosts never write one file at once.

### Parts

| Part | Procedures | Notes |
|---|---|---|
| 2-0 | none: the write connection and the write harness | **Done 2026-11-23**, below. |
| 2a | `settings`, in three parts: the `host_settings` row (`branchPrefix` get and set, `chatRetention`, `claudeInstructions`, `worktreeLocation`; **done 2026-11-23**, below), `agentConfigs` (7; **done 2026-11-23**, below), then `roles` (6) and `claudeRoles` (4; **done 2026-11-23**, below) | `roles` and `claudeRoles` also write files in the Claude config folder; recorded in a scratch `HOME`. |
| 2b | `config`: `updateConfig`, `writeConfigFile`, `shouldShowSetupCard`, `getWorkspaceRunDefinition` | **Done 2026-11-23**, below. The config parser was checked against the original's on its own before the procedures moved. |
| 2c | `filesystem` writes: `writeFile`, `createDirectory`, `createUniqueEntry`, `removeEmptyDirectory`, `removeFileIfUnchanged`, `deletePath`, `movePath`, `copyPath` | The riskiest: a wrong write loses data. Recorded on fixtures only, with the same lock folder and revision format. |
| 2d | `attachments` upload, read, delete | The file extension comes from the same `mime-types` data the original uses. |

### The owner's answers (2026-11-23)

1. `filesystem.deletePath` with `permanent: false` still deletes for good: the trash is never
   wired ([fs.ts L878](https://github.com/viko-nexus/organon/blob/3ddf3cd9c4ae55043f049dea4a23eaaa23438a72/app/packages/workspace-fs/src/fs.ts#L878)). Rust does the same;
   fixing it in Organon is a separate task.
2. `settings.roles.create` and `setProvider` write in several steps, not in one transaction.
   Rust behaves as the original: its database writes for one call go in one transaction, and on
   any error nothing is committed and the call goes back to the original, which then runs it as
   it always does, partial writes included. Files written before such an error are handled in 2a.
3. Classes B and C wait for their waves. `attachments.importFromCloud` and
   `materializeIntoWorkspace` call a cloud API: which server they reach is checked before wave 5
   (hard rule 1). Both are now removed: `materializeIntoWorkspace` under D-80 step 3,
   `importFromCloud` on 2026-12-22 ([D-112](../product/decisions.md#d-112--2026-12-22--test-base-urls-for-the-usage-readers-and-the-last-cloud-leftovers-go)).

### 2-0: writing, and proving a write

- **The write connection.** `db::open_read_write` opens the database with the pragmas
  host-service sets (WAL, `busy_timeout` 5000, `foreign_keys` on) and never creates a file.
  `procedures::write_db` runs a write on the one write connection the front door keeps, in a
  `BEGIN IMMEDIATE` transaction, so it waits for the original's write lock instead of failing on
  a stale snapshot. It commits only when the write succeeds; on any error, a panic included,
  nothing is committed and the call goes back to the original.
- **The write harness.** `record` and `replay` take `--effects cases/<wave>.effects.json`
  ([effects.rs](../../app-rs/crates/host/src/effects.rs)). At the start it copies the database
  (`VACUUM INTO`) and the named folders. Before each call it puts both back: the tables that
  differ, deleted and inserted again from the copy in one transaction with their rowids, and the
  folders, copied back with modes and modification times. After the call it keeps, beside the
  answer:
  - the rows each table gained, lost and changed, by primary key. The rowid counts: a row
    deleted and inserted again moves to the end of the table's scan order, which callers such as
    `tagFolders.list` show;
  - the files each folder gained, lost and changed: content, mode, symlink target. A file
    rewritten with the same bytes reads as `touched`;
  - the messages on `/events`, minus the types the config lists in `ignoreEvents`. The port
    scanner's `port:changed` fires on its own, for terminals the copied database names.
- **Ids and times.** An id is fresh unless the input, the copied database, the folders or both
  recording runs hold it (an id both runs wrote is a constant, compared as written). A fresh id
  is written `<uuid-N>`, numbered in order of first appearance, the answer first and objects in
  key order: an id the answer returns must be the id the row holds. A time inside the call's
  window is written `<now:int>`, `<now:real>` or `<now:text>` by how it is stored, and `<now>`
  inside longer text. Lists of rows and files are sorted by their content as normalized; two
  items that differ only by ids nothing else numbers are an error, since their order would be
  random.
- **Checked on every call.** The restore is checked: the database and the folders must read as
  the starting state, or the run stops. After the settle time they are checked again, so a
  background write is never taken for the call's. Each case keeps a hash of the starting state,
  and a replay from another state stops.
- **Only scratch copies.** The harness takes only a scratch folder that prepare-recording.sh
  marked (`.organon-next-scratch`). It refuses a database under `.organon` or `.paradev`, a
  scratch folder that looks like a home folder, and any watched folder outside the scratch
  folder, inside its `data/`, under `.paradev`, or overlapping another.
- **Running it.** [replay-waves.sh](../../app-rs/scripts/replay-waves.sh) prepares a scratch
  folder, starts the isolated original and the front door, records every wave and replays it
  against both; a wave with an effects file runs with `--effects`.
- **Results.** [wave2-0.calls.jsonl](../../app-rs/cases/wave2-0.calls.jsonl) holds 7 writes,
  all still answered by the original: a settings row, two refused inputs, an agent config with
  a fresh id, a query that may write, a tag folder with its event, and an agent whose role files
  land in the scratch Claude folder. Recorded twice, no noise. Replayed: 7 of 7 against the
  original and against the front door. A copy of the cases with four planted differences (a
  wrong value written, an answer id that is not the row's, a missing event, a missing file)
  fails on exactly those four. Every wave, recorded fresh: 275 of 275 against both hosts.
- **From the review** (one round):
  - the restore ran with foreign keys on, which the bundled SQLite turns on by default: a
    restored parent emptied its child tables through `on delete cascade`. It now runs with them
    off and is checked afterwards;
  - the folder guard trusted any folder next to the database and `$HOME` as written; it now
    needs the marker;
  - times kept their storage kind, ids are numbered in key order, ties and key collisions are
    errors, constant ids are kept;
  - replay-waves.sh refuses a port still in use and stops its hosts on exit;
  - a failed start or restore no longer leaves copies or skips the folders.

  After the fixes, again 275 of 275 against both hosts. Planted differences, a time stored as
  text in place of a number among them, all fail; so does a replay from another starting state
  and a second run while a host is still up.
- **Found on the way.** `tagFolders.upsert` deletes the row and inserts it again in one
  transaction ([tag-folder-store.ts L170-L182](https://github.com/viko-nexus/organon/blob/3ddf3cd9c4ae55043f049dea4a23eaaa23438a72/app/packages/host-service/src/tag-folders/tag-folder-store.ts#L170-L182)),
  so an edited folder moves to the end of the scan order. Its port in wave 4 must do the same.

### 2a, first part: the settings row

- **Ported** ([settings.rs](../../app-rs/crates/host/src/procedures/settings.rs)): the nine
  procedures on `host_settings` row 1. `branchPrefix.get`, `chatRetention.get`,
  `claudeInstructions.get` and `worktreeLocation.get` read it; the setters upsert it as drizzle
  does (insert row 1, or set the columns on the row there) through `write_db`, the first Rust
  writes. `branchPrefix.gitInfo` asks git and `gh` and moves in wave 5.
- **Left to the original:**
  - input its zod schema would refuse, so its error message is the answer. Nothing is written
    before that check;
  - superjson meta other than `undefined` values, such as a `Date` sent where a string is
    expected;
  - `worktreeLocation.get` with no settings row: the original inserts one from a legacy
    setting in its own environment;
  - `chatRetention.set` with `-0`.
- **Found on the way:** zod 4.6 measures `z.string().max()` in code points, not UTF-16 units
  (`$ZodCheckMaxLength` in the installed `zod@4.6.6`, `v4/core/checks.js` lines 271-274; no
  public link checked): 4,001 emoji pass `max(8_000)` and 8,001 do not. Rust counts
  the same way; the recording showed it before the code did.
- **From the review** (one round):
  - superjson's `undefined` annotation now makes its key absent, whatever the JSON holds there:
    `mutate({ path: undefined })` arrives as `{"path": null}` with that annotation, and zod
    refuses it. Rust had read the `null` and written it;
  - `branchPrefix.get` reads both columns in one statement, as the original does;
  - a stored value better-sqlite3 hands over differently goes to the original: a BLOB (a
    `Buffer`), a REAL that is not finite, an INTEGER past 2^53.
- **Before the front door answers for Organon** (not today; it only runs in replays). Each is
  tracked in [milestone-a.md](milestone-a.md#a0-risks-before-going-live):
  - start it with the original's `HOME` and `ORGANON_HOME_DIR`. `worktreeLocation` builds its
    paths from them, and nothing checks that the two hosts match;
  - make the original's first-run insert in `getHostWorktreeBaseDir` tolerate a row that
    appeared since its select (`onConflictDoNothing`, then select again). Until now one thread
    wrote that row; with Rust writing it too, an empty `host_settings` can race;
  - calls in one batch are written in the order they finish here, not in the order sent.
  - wave 1's reads take input without superjson's `undefined` annotations: a call that marks a
    required key `undefined` gets Rust's answer, not zod's refusal. No write follows.
  - start it with the original's `TMPDIR` (and `TMP`, `TEMP`): the filesystem writes of 2c take
    their path locks in `os.tmpdir()`, and the two hosts only exclude each other when they use
    the same folder.
- **Harness:** a call can name `setup` SQL, run on the restored database before the call, for a
  state such as a missing settings row or a stored value. Its changes show in the case's
  effects on both sides. The front door now gets the original's `ORGANON_HOME_DIR` and
  `HOST_MANIFEST_DIR` in replay-waves.sh.
- **Results.** [wave2a1.calls.jsonl](../../app-rs/cases/wave2a1.calls.jsonl), 72 calls:
  - recorded twice with no noise;
  - 60 of 60 against the original and against the front door;
  - Rust answered 45. The other 15 are refused input (14) and the get with no row (1).

  Every wave recorded fresh: 335 of 335 against both hosts.

### 2a, second part: the agent configs

- **Ported** ([agent_configs.rs](../../app-rs/crates/host/src/procedures/agent_configs.rs)):
  `settings.agentConfigs` `list`, `add`, `update`, `restoreDefault`, `remove`, `reorder` and
  `resetToDefaults`, with the role helpers from `terminal-agents/agent-roles.ts` and
  `role-providers.ts`.
- **`list` writes too.** On the way to its answer it:
  - seeds the defaults into an empty table;
  - gives untouched presets their fork args;
  - moves legacy `--agent` agents under their provider;
  - gives role rows an agent.

  Rust reads first, in one snapshot, and takes the write lock only when one of these has work.
  It then runs them in one transaction: the original runs them as separate statements, and ends
  in the same state. Seeding stays with the original (below).
- **The presets** come from
  [host_agent_presets.json](../../app-rs/crates/host/src/procedures/host_agent_presets.json),
  written by [host-agent-presets.ts](../../app-rs/scripts/host-agent-presets.ts) from the
  TypeScript. Run it again when `builtin-terminal-agents.ts` changes. The same file holds
  `JSON.stringify` vectors (control characters, quotes, astral characters, U+2028, key order),
  and a test checks that Rust writes stored JSON the same way.
- **JavaScript key order:** an object lists array-index keys first, ascending. `env` objects are
  stored and answered in that order (`js::property_order`).
- **Left to the original:**
  - input zod refuses, now with superjson's nested `undefined` annotations (`patch.label`)
    applied first;
  - stored JSON with an escaped lone surrogate, which JavaScript reads and a Rust `String`
    cannot hold. The harness cannot record such an answer either (serde refuses it), so this
    fallback is covered by a unit test only;
  - an empty `host_agent_configs` table, for `list`, `add` and `resetToDefaults`. The original
    seeds an empty table from several procedures (`sessions.capabilities`, `roles.list`), each
    reading and then inserting. Seeding here as well could interleave with one of those and
    seed twice; the original's one thread cannot race itself;
  - `env` with a key `__proto__`, `constructor` or `prototype`, stored or sent: superjson
    refuses to send an answer holding one, and the original breaks off its stream (after the
    write, for `add`);
  - an `undefined` annotation on a key inside `env`: superjson puts the key back as
    `undefined`, which `z.record` refuses;
  - a stored `display_order` past 2^53, which JavaScript rounds.
- **The front door breaks its stream when the original breaks its own.** Before, it answered
  the calls left open with its own `INTERNAL_SERVER_ERROR` ("closed the stream before
  answering"). Now the client fails the same way it fails against the original. A refused
  connection or an error status from the original still gets that error.
- **Harness:** a broken stream is recorded as an outcome of its own (`brokenStream`).
- **Still open** (listed for when the front door answers for Organon):
  - the original's `runOnProvider` reads the highest order, then inserts outside a
    transaction, so a Rust `add` between the two can give two agents the same order;
  - `adoptRoleKeys` can fail once with `SQLITE_BUSY_SNAPSHOT` if Rust commits between its read
    and its write. That is a one-off error, not bad data.
- **Results.** [wave2a2.calls.jsonl](../../app-rs/cases/wave2a2.calls.jsonl), 50 calls; `setup`
  SQL builds each case: an empty table, an untouched preset without fork args, a legacy agent,
  a role without an agent, a disabled agent, a missing provider, odd stored JSON.
  - recorded twice with no noise;
  - 50 of 50 against the original and against the front door;
  - Rust answered 36. The other 14 are refused input, the empty table, and the prototype,
    record and large-order cases above.

  Every wave recorded fresh: 397 of 397 against both hosts.
- **Recorded cases hold the machine's agent configs, `env` values included** (API tokens among
  them). They stay in the scratch folder and in `cases/*.cases.jsonl`, which git ignores; only
  the calls are committed.

### 2a, third part: roles and their Claude files

**Removed 2026-12-16** (D-98, [#351](https://github.com/viko-nexus/organon/pull/351)): the roles are agents now, so
these procedures and files left both hosts. What follows is the record of the port, linked at the
last commit that had them.

- **Ported:**
  - [roles.rs](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/crates/host/src/procedures/roles.rs): `settings.roles` `list`,
    `create`, `update`, `setProvider`, `runAllOnProvider` and `remove`;
  - [claude_roles.rs](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/crates/host/src/procedures/claude_roles.rs):
    `settings.claudeRoles` `get`, `save`, `reset` and `skills`, with the agent-file format
    (`role-file.ts`) and the file helpers (`claude-roles.ts`).
- **Files.** A role run on Claude needs `<config>/agents/<key>.md` and
  `<config>/roles/<key>.settings.json`. Rust writes them as the original does: only when
  missing, through a temporary file and a rename. The database writes of a call commit in one
  transaction after the files. A call that fails and goes back to the original finds the same
  files and leaves them, so it ends the same way.
- **The shipped roles and test vectors** come from
  [claude_roles.json](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/crates/host/src/procedures/claude_roles.json), written by
  [claude-roles-vectors.ts](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/scripts/claude-roles-vectors.ts) from the TypeScript.
  The file holds the five shipped files, 11 agent files parsed and 44 rendered by the original
  (CRLF, unclosed frontmatter, all three `skills` forms, quoted values, skill sections, line
  separators), and the files `ensureClaudeRoleFiles` writes for odd labels. Rust matches every
  one. Run the script again when the role files or their defaults change.
- **Left to the original:**
  - input zod refuses;
  - a file read that fails other than for a missing file;
  - a skill or plugin path the original would trip on: a plain file among the skill folders, a
    relative or non-string `installPath`, `plugins` that is not an object;
  - two skill names `localeCompare` calls equal;
  - a plugins file serde cannot parse though `JSON.parse` can, and a `null` plugin entry;
  - a relative Claude config folder, which would resolve against each process's own folder;
  - a role key in the database that `assertRoleName` refuses;
  - a `save` whose later read would fail: checked before the write, so a call handed back finds
    the file as it was;
  - a role created while a Claude provider row has `""` as its parent: the original inserts the
    role, then fails to find that provider;
  - `host_roles.enabled` stored as text or a blob;
  - an empty agent table, as in part 2.
- **Found in the original** (not changed here): `settings.claudeRoles.skills` fails for every
  call when `<config>/skills` holds a plain file, such as a `.DS_Store` Finder leaves. It reads
  `<name>/SKILL.md` for each entry, and a file gives `ENOTDIR`, which it does not catch
  ([claude-roles.ts L254-L267](https://github.com/viko-nexus/organon/blob/830412225a2c312ea1e7ca5888fbb3baa6beddad/app/packages/host-service/src/terminal-agents/claude-roles/claude-roles.ts#L254-L267)).
  The real `~/.claude/skills` holds no plain file today.
- **Harness:**
  - prepare-recording.sh builds a Claude folder for the isolated original: user skills, two
    plugins (one enabled), a customized shipped role, and an agent file with odd frontmatter;
  - the write waves now list `ignoreTables: ["workspaces"]`. While recording 2a3, the isolated
    original synced the refs of a real worktree the copied database names, inside a call's
    window. That table is still restored, but not compared. No wave 2 procedure writes it.
- **Results.** [wave2a3.calls.jsonl](../../app-rs/cases/wave2a3.calls.jsonl), 44 calls:
  - recorded twice with no noise;
  - 44 of 44 against the original and against the front door;
  - Rust answered 34; the other 10 are refused input and the `""` parent case.

  Every wave recorded fresh: 441 of 441 against both hosts.

### 2b: the project config

- **The parser first.** host-service reads `.organon/config.toml` with smol-toml 1.9.1, which
  implements TOML 1.1 (`\e` and `\x` escapes, inline tables over several lines). Rust's TOML
  crates follow other versions and give other messages, so
  [project_config.rs](../../app-rs/crates/host/src/project_config.rs) follows smol-toml's
  parser step by step, on UTF-16 units as JavaScript reads them. It is checked against
  [project_config_vectors.json](../../app-rs/crates/host/tests/project_config_vectors.json),
  written by [project-config-vectors.ts](../../app-rs/scripts/project-config-vectors.ts) from the
  installed smol-toml and `shared/project-config`:
  - 141 TOML documents: values, and for refused ones the message, line and column;
  - 30 configs through the zod schema, each resolved for the local and the cloud environment;
  - 3 configs with a personal `config.local.toml`;
  - 9 v1 `config.json` conversions;
  - 18 `JSON.stringify(_, null, 2)` outputs: numbers as JavaScript writes them (`1e+21`,
    `0.000001`, `1e-7`), keys in JavaScript's order.

  The script resolves smol-toml through the shared package, so it reads the version
  host-service runs. Run it in a checkout whose `app/` has `node_modules`.
- **Ported** ([config.rs](../../app-rs/crates/host/src/procedures/config.rs)):
  `shouldShowSetupCard`, `getWorkspaceRunDefinition`, `updateConfig` and `writeConfigFile`,
  with the v1 files (`config.json`, the user override in the app folder, `config.local.json`
  and its before/after lists, the `<key>.sh` fallbacks).
- **Left to the original:**
  - a config the original refuses or that holds a date or time: its messages (smol-toml's,
    zod's, `JSON.parse`'s) and its `null` answers come from it;
  - a `__proto__` key: zod skips it in a record and reports it in a strict object;
  - values nested more than 64 levels deep: no config takes them, and the parser then never
    recurses deep enough to run out of stack (smol-toml itself stops at 1000);
  - a JSON file serde cannot parse, which `JSON.parse` may read: before `updateConfig` would
    overwrite it, and wherever v1 files are read;
  - a write that fails, before anything is written in its place;
  - a project id zod's `uuid()` refuses, a missing project, one without a repository path.
  This last rule now also covers `getConfigContent` and `getConfigFiles` from wave 1d.
- **serde_json** now parses floats exactly (`float_roundtrip`), so a number read and written
  back by `updateConfig` keeps its value.
- **From the review** (one round, no input found that the original refuses and Rust accepts):
  `-9223372036854775808` no longer overflows the safe-integer check; nesting is capped as above
  and tested at 64, 65, 1000 and 1001 levels; `writeConfigFile` parses up to 200,000 characters
  off the async threads.
- **Results.** [wave2b.calls.jsonl](../../app-rs/cases/wave2b.calls.jsonl), 56 calls on 15 config
  folders that prepare-recording.sh builds (TOML, TOML with a personal file, broken TOML, v1 JSON
  with overlays and odd numbers, `.sh` fallbacks, a user override, git folders for the local
  file's exclude entry):
  - recorded twice with no noise;
  - 56 of 56 against the original and against the front door;
  - Rust answered 36. The other 20 are the cases above.

### 2c: filesystem writes

- **Ported** ([fs_write.rs](../../app-rs/crates/host/src/procedures/fs_write.rs)): `writeFile`,
  `createDirectory`, `createUniqueEntry`, `removeEmptyDirectory`, `removeFileIfUnchanged`,
  `deletePath` and `movePath`, following workspace-fs `fs.ts` step by step:
  - the root checks: lexical containment by whole path components (`isPathWithinRoot`), then the
    realpath, dangling-symlink and ancestry checks (`assertRealpathWithinRoot` and the two it
    calls);
  - the path lock: the same folder, `os.tmpdir()/organon-workspace-fs-locks/<sha256 of the
    path>`, taken over after 30 s. Both hosts take the same lock for the same file. Rust never
    waits for a lock someone holds: it hands the call back, and the original waits on its own
    5 s clock, as it would alone;
  - the atomic write: a temporary file beside the real target, the target's mode copied onto
    it, then a rename;
  - the revision, `${mtimeMs}:${size}`, with the number written as Node writes it.
- **Kept as the original does it.** These are the original's behaviour today, ported as they
  are; changing them is a separate decision:
  - `writeFile` is not confined to the workspace root. host-service passes it no root, so it
    writes wherever the path points, through symlinks too (cases 18 and 22 write outside);
  - `deletePath` always deletes for good. host-service passes no `trashItem`, so
    `permanent: false` deletes too.
- **Left to the original:**
  - every error: Node's errno messages, `WorkspaceFsPathError`'s, zod's. Each check that can
    fail runs before anything is written, so a call handed back has changed nothing;
  - base64 content that is not canonical, and text with an encoding other than UTF-8: Node
    reads them its own way;
  - a case-only rename (`Foo.txt` to `foo.txt`) of a path that is not ASCII: JavaScript's
    `toLowerCase` and Rust's may follow different Unicode versions;
  - `copyPath`: the desktop never calls it (in `app/apps` only the clipboard's
    `external.copyPath` has that name), and `fs.cp` has rules of its own.
- **When a write fails halfway**, a call cannot be handed back unchanged:
  - a new file (`create` without `overwrite`) that fails while its bytes are written is removed
    again, then handed back;
  - a folder delete that fails partway is handed back: the original deletes what is left and
    reports the error, as it would have alone;
  - if the lock folder cannot be removed after the work, Rust answers and the lock goes stale
    after 30 s; the original would throw there;
  - if the file is removed between Rust's write and the `stat` after it (another process, in
    that instant), Rust hands back with the write done. The original then answers `exists`
    (create-only), `conflict` (`ifMatch`) or makes `Untitled-2` beside the `Untitled` left
    behind, where alone it would have thrown the `stat` error.
- **The fixture.** prepare-recording.sh builds `wfix`, a workspace root with a file of fixed
  time (its revision is known before a call), an executable, empty and full folders, 100
  `busy` names for `exhausted`, symlinks into and out of the root, dangling ones both ways,
  `Foo.txt` for the case-only rename, and `wfix-outside` beside it. A workspace row points at
  `wfix`. The harness compares both folders after each call, modes and symlink targets
  included.
- **Results.** [wave2c.calls.jsonl](../../app-rs/cases/wave2c.calls.jsonl), 81 calls:
  - 81 of 81 against the original and against the front door;
  - Rust answered 52. The other 29 are 26 errors, the loose base64, the `latin1` text and
    `copyPath`.

  Every wave recorded fresh: 578 of 578 against both hosts; Rust answered 411 of them.
- **From the review** (one round):
  - the path lock no longer waits (above). Waiting in both hosts doubled the timeout, and a
    call Rust gave up on could still succeed in the original's second wait;
  - a lock path that is a dangling symlink no longer spins: Rust hands back after three tries.
    The original spins there with no sleep and no deadline
    ([fs.ts L318-L327](https://github.com/viko-nexus/organon/blob/14ab33c44c414b79f8bdb90dfc1488f02f45ef9f/app/packages/workspace-fs/src/fs.ts#L318-L327)):
    a bug of Organon's own, fixed in [#102](https://github.com/viko-nexus/organon/pull/102),
    where it now waits like for a held lock and times out;
  - a `TMPDIR` that is relative, or that is not UTF-8, makes Rust hand back the calls that need
    the lock: the original's folder cannot be known for sure then.

### 2d: attachments

- **Ported** ([attachments.rs](../../app-rs/crates/host/src/procedures/attachments.rs)):
  `attachments.upload`, `read` and `delete`, with the store of `storage.ts`. The store root is
  `HOST_MANIFEST_DIR/attachments`, or the app folder's `host/standalone/attachments`. It holds
  one folder per attachment with its bytes (`<id>.<extension>`, mode 600), a `metadata.json`
  written last, and the `.by-file-id` index.
- **Media types.** The extension comes from mime-types' table.
  [mime_extensions.json](../../app-rs/crates/host/src/procedures/mime_extensions.json) is
  written by [mime-extensions.ts](../../app-rs/scripts/mime-extensions.ts) from the version
  host-service resolves (mime-types 3.0.2, mime-db 1.54.0, 1,015 types). Run it again when
  either changes. A type with no extension becomes `application/octet-stream`, as in
  `mediaTypeOf`.
- **`read` stamps `lastUsedAt`** in the metadata before it returns the bytes
  (`handOutAttachment`). Rust keeps the parsed metadata's key order, JavaScript's included
  (integer keys first), and writes it back with `JSON.stringify(_, null, 2)`.
- **Left to the original:**
  - every error, and each check that ends in one: an unknown or not-ASCII media type, base64
    that is not canonical, an attachment that is missing, too large or has metadata that is
    broken or not an object;
  - metadata `JSON.parse` might read differently from serde: bytes that are not UTF-8, a lone
    surrogate escape, a number out of range, a `__proto__` key;
  - a `fileId` that is truthy but not a string, which makes the original throw;
  - `importFromCloud`, `materializeIntoWorkspace` (both call the cloud; both since removed, D-80
    step 3 and D-112) and the daily sweep.
- **When a write fails halfway:**
  - an upload that fails after its folder exists removes the folder again, then hands back.
    A folder without metadata is invisible to `read`, and the sweep skips it forever;
  - a `read` reads the bytes before it stamps, so a file that cannot be read changes nothing.
    It answers only for a regular file within the 25 MiB limit; a device or a larger file is
    the original's to read or refuse;
  - a `delete` whose folder cannot be removed after the index entry went hands back. The
    original then finds no index entry and gives the same error.
- **Two processes on one store.** Inside the original every reader of `metadata.json`
  (`agents.run`, chat attachments, the sweep) runs on one thread, so a write is never seen half
  done. Rust stamps through a temporary file and a rename instead. It keeps the file's mode and
  hands back a `metadata.json` that is a symlink or has other links, which the original writes
  through. Files that are not UTF-8 in `HOST_MANIFEST_DIR`, `ORGANON_HOME_DIR` or `HOME` turn the
  attachment procedures off: Node reads such a path with the bad bytes replaced.
- **Before the front door answers for Organon:**
  - a Rust `delete` while the original's `agents.run` hands out the same attachment can make
    `agents.run` fail with ENOENT instead of "not found";
  - the front door refuses a `/trpc/` body over 64 MiB with a bare 413
    ([front_door.rs](../../app-rs/crates/host/src/front_door.rs)). The original has no limit.
    A batch of uploads over 64 MiB in total would fail here, so pass such bodies to the
    original instead;
  - the daily sweep stays in the original, and it relies on one JavaScript thread running
    from the metadata read to the rename. A Rust `read` can stamp an attachment in that window.
    The sweep then removes an attachment that was just used. The original alone would answer
    `NOT_FOUND` a moment later instead. The window is one synchronous block, once a day, and
    only for attachments unused for 30 days.
- **The file-id index** is unlinked when it names the id the *metadata* holds, not the one asked
  for: deleting a folder reached through a symlink unlinks its target's index entry, as the
  original does. The replay found this.
- **The fixture.** prepare-recording.sh fills the store with 14 entries:
  - a plain one with a file-id index entry;
  - metadata in odd key order with odd numbers;
  - one over the size limit;
  - broken JSON, `null`, a string, a lone surrogate, a `__proto__` key;
  - a missing file, an unknown media type, a numeric `fileId`, an index entry naming another
    attachment;
  - a folder that is a file, and one that is a symlink.

  The host sweeps the store when it starts. Entries that must stay get a recent `lastUsedAt`;
  the others are stamped by that sweep. So "no `lastUsedAt` yet" is covered by a unit test
  against Node's output instead (`a_stamp_keeps_javascripts_key_order_and_numbers`).
- **Results.** [wave2d.calls.jsonl](../../app-rs/cases/wave2d.calls.jsonl), 43 calls:
  - 43 of 43 against the original and against the front door;
  - Rust answered 19. The other 24 are errors (zod, not found, too large, unsupported type,
    the original's `TypeError`s) and the cases listed above as the original's.

  Every wave recorded fresh: 621 of 621 against both hosts; Rust answered 428 of them.

## Wave 3: git writes, projects and workspaces

### What the survey found (2026-11-26)

Read at [`3487cc3cd`](https://github.com/viko-nexus/organon/tree/3487cc3cd/app/packages/host-service/src/trpc/router), after phase 12.

- **Project writes send events.** Every project row write ends in `project:changed` on the
  original's event bus
  ([local-project-store.ts L75](https://github.com/viko-nexus/organon/blob/3487cc3cd/app/packages/host-service/src/projects/local-project-store.ts#L75),
  called from `updateLocalProject` at L114). Workspace row writes end in `workspace:changed` the
  same way (`insertLocalWorkspace`, `updateLocalWorkspace`).
- **Git writes mark the original's status cache.** `stageFile`, `commit`, `checkoutBranch` and
  the other index and ref writes call `invalidateStatus` (14 calls in
  [git.ts](https://github.com/viko-nexus/organon/blob/3487cc3cd/app/packages/host-service/src/trpc/router/git/git.ts#L130-L139)).
  Without that mark, the next `git.getStatus`, still answered by the original until wave 4,
  can serve the status from before the write.
- **Workspace creation and deletion drive terminals and agents.** `workspaces.create` starts
  them (`dispatchSugarAgents`); `workspaceCleanup.destroy` stops them
  (`disposeSessionsByWorkspaceId`, `closeChats`). Those are waves 4 and 6.
- **GitHub calls inside these routers** belong to wave 5: `searchGitHubIssues`,
  `searchPullRequests`, `getPullRequestRowDetails`, `getRepoContributors`,
  `replyToReviewThread`, `setReviewThreadResolution`, `getCheckJobLogs`,
  `getPullRequestThreads`.

### Proposed: a bridge to the original's event bus

A private route in host-service, behind the same secret as the front door, where the Rust host:
- publishes `project:changed`, `workspace:changed` and `git:changed`;
- marks a workspace's git status as changed.

It is TypeScript inside host-service, so it goes when host-service retires (phase 13 step 7).
Without it, wave 3 waits for the event bus to move in wave 4a.

### Parts

| Part | Procedures | Needs |
|---|---|---|
| 3-0 | The bridge, and the harness recording its messages next to the original's events | none |
| 3a | `project` reads: `list`, `get`, `findByPath`, `findBackfillConflict`, `listDeleted`, `deletionImpact`, `detectExternalWorktrees`; `workspaceCreation` reads: `listProjectWorktrees`, `searchBranches`, `searchRemoteBranches` (removed 2026-12-22, D-112) | none |
| 3b | `project` settings: `update`, `setIcon`, `setColor`, `setWorktreeBaseDir`, `setNamingInstructions`, `setSparseCheckoutPaths`, `setBranchPrefix` | the bridge (`project:changed`) |
| 3c | `git` index and ref writes: `stageFile`, `unstageFile`, `stageAll`, `unstageAll`, `discardChanges`, `discardAllUnstaged`, `discardAllStaged`, `commit`, `checkoutBranch`, `renameBranch`, `setBaseBranch` | the bridge (status mark), scratch repositories |
| 3d | `git` network writes: `push`, `fetchBranches` | the bridge; credentials resolved as the original does; a local bare remote in replays |
| 3e | `project` lifecycle: `create` (every mode), `initializeGit`, `setup`, `remove`, `restore`, `purge`; `workspaceCreation.adopt` | the bridge; scratch folders and repositories |
| wave 4 | `project.setTagSetting`, `project.deleteTagSetting` (deprecated): they write tag folder settings and send those events too, so they move with `tagFolders` writes | the event bus |
| after waves 4 and 6 | `workspaces`: `create`, `createLocal`, `createEnqueued`, `createLocalEnqueued`, `restore`, `createSession`, `aiRename`, `generateBranchName`; `workspaceCleanup`: `inspect`, `destroy`; `workspace.delete` | terminals (wave 4) and agents (wave 6) |

### Questions for the owner

1. The bridge now, so wave 3 goes ahead (recommended), or wave 4a first?
2. Workspace create, restore and destroy move after waves 4 and 6, since they start and stop
   terminals and agents (recommended)?

### The owner's answers (2026-11-26)

"setuju semua": the bridge now, and workspace create, restore and destroy after waves 4 and 6.

### 3-0: the bridge

- **host-service:** `POST /front-door/bridge` ([front-door-bridge.ts](../../app/packages/host-service/src/front-door-bridge/front-door-bridge.ts)).
  - It is behind the host secret, as every protected route is.
  - It takes up to 100 messages:
    - `project` with `created`, `updated` or `deleted`;
    - `workspace` with `created` or `updated`;
    - `gitStatus`.
  - For each message it runs what the original runs after its own write: `emitProjectChanged`,
    `emitWorkspaceChanged` or `gitStatusStore.recordChange`. It reads the row after the Rust host
    has committed, so the event carries what the database holds.
  - A row it cannot find is reported in `missing` and sends nothing. An unknown message is a 400,
    a body over 64 KB a 413, and an id is at most 200 characters.
  - A deleted workspace is not a message. Its event needs only the id, but the original's delete
    also cancels the naming job and reports telemetry from the removed row
    (`emitLocalWorkspaceDeleted`). That stays with workspace deletion, after waves 4 and 6.
  - Project tag settings are not passed: the two procedures that send them move to wave 4.
  - For 3e: a project restore also brings back its workspaces (`unarchiveLocalWorkspace`), so
    its port sends a `workspace` `created` message for each one.
- **Rust:** `Bridge::publish` ([bridge.rs](../../app-rs/crates/host/src/bridge.rs)).
  - It posts the messages with the host secret after the write has committed, with a 5 second
    limit per try.
  - A failed connection or a 5xx is tried once more, because a lost event leaves the UI showing
    the old state. A 4xx is not retried: it would be refused again.
  - The front door hands it to every procedure through `Ctx`. No procedure uses it yet.
- **Tests:**
  - The bridge's events equal the ones the original sends for the same rows: a project updated
    and deleted, and a workspace created.
  - A missing row sends nothing.
  - A `gitStatus` mark makes the next status read walk the tree again.
  - The route needs the secret and refuses unknown messages.
  - Through the real host app (`createTestHost`), the bridge broadcasts on the host's own bus and
    answers 401 without the secret.
  - Rust:
    - the body and the bearer secret are sent as expected;
    - a 5xx is tried twice and a 400 once;
    - nothing is sent for no messages;
    - the debug output holds no secret.
- **Replay:** every wave recorded fresh and replayed, 622 of 622 against the original and 622 of
  622 against the front door. Nothing changed for the procedures already ported.
- **On the way:** `prepare-recording.sh` copies the live database through a read-only connection,
  so it needs Organon running. With Organon stopped, the database has no `-shm` file, and a
  read-only open fails with "unable to open database file".

### 3a, first part: project reads

- **Ported** ([project.rs](../../app-rs/crates/host/src/procedures/project.rs)), every one
  `protectedProcedure`:
  - `project.list`: the live projects with their tag folder settings as the caller sees them
    (the same `getAllTagFolderSettings` rule as `tagFolders.list`, now shared in
    `tag_folders.rs`). It keeps the name fallback `name || basename(repoPath)` and
    `updatedAt || createdAt`.
  - `project.get`: a live project, or `null`. `repoPathExists` is a `stat` that follows links
    and asks for a directory. `sparseCheckoutPaths` follows `parseSparseCheckoutPaths`. Stored
    text that is not JSON goes to the original, since `serde_json` and `JSON.parse` may disagree
    on what is not JSON.
  - `project.findBackfillConflict`: always `{ conflict: null }` for valid input.
  - `project.listDeleted`: the name fallback `name || last path segment || id`,
    `purgeAt = deletedAt + 30 days`, and the count of workspaces deleted with the project.
  - `project.deletionImpact`: per live workspace, its running terminals (active, no dispose
    asked) and their running agents (no end), with `lastActiveAt` the latest of the three
    times, or `null`.
  - Input zod would refuse (not a UUID, an empty path) goes to the original, which answers
    with its own error.
- **Fixtures** ([prepare-recording.sh](../../app-rs/scripts/prepare-recording.sh)), in the
  scratch database only:
  - a project deleted a day ago, with two workspaces deleted with it and one archived earlier;
  - one with a trailing slash, no update time, ten odd sparse entries and three workspaces;
  - one whose folder is missing, one whose path is a file, and one with sparse text that is not
    JSON.
- **Kept out of the fixtures, on review:**
  - **Empty names.** At start the host fills them and stamps `updatedAt`, which would race the
    recording.
  - **Terminal rows.** The host's reaper ends sessions no daemon holds.
  - **Where they are covered instead:** Rust unit tests cover the name fallbacks and
    `deletionImpact`'s counting, with terminals and agents in every state, on an in-memory
    database.
- **Results:** [wave3a.calls.jsonl](../../app-rs/cases/wave3a.calls.jsonl) holds 23 calls,
  23 of 23 against the original and 23 of 23 against the front door.
  - 14 were answered in Rust.
  - 9 went to the original, as designed: the 3 calls without the secret, the 5 with input zod
    refuses, and the 1 with sparse text that is not JSON.
- **Every wave, recorded fresh:**
  - First run:
    - original 642 of 645, front door 644 of 645;
    - all 4 differences are rows in `terminal_sessions` and `terminal_agent_bindings`;
    - the host's terminal reaper wrote them to the copied data during a call's window, in
      `settings.agentConfigs.list`, `config.writeConfigFile` and `attachments.read`, procedures
      that do not touch terminals.
  - Rerun of those waves with wave 3a: all match on both hosts (172 of 172).
  - The reaper's timing can still flake a write wave. Wave 4, which ports terminals, will need
    the harness to account for it.
- **Moved to 3a, second part:** `project.findByPath`, `project.detectExternalWorktrees`,
  `workspaceCreation.listProjectWorktrees`, `searchBranches` and `searchRemoteBranches` (removed
  2026-12-22, D-112). They run git, scan the home folder or reach the cloud, and need their own
  fixtures.

### 3a, second part: worktree and branch reads

- **Ported** ([workspace_creation.rs](../../app-rs/crates/host/src/procedures/workspace_creation.rs)):
  - `workspaceCreation.listProjectWorktrees`:
    - `git worktree list --porcelain`, parsed as `parseWorktreeList` does;
    - each worktree that is not bare or prunable and has a branch is matched to a live workspace,
      by real path first and then by branch;
    - the main worktree is the one at the project's real path.
  - `workspaceCreation.searchBranches`:
    - the branches come from `for-each-ref`, local and `origin/`, merged by name;
    - they are ranked with the default branch first (`origin/HEAD`, else `main`), then by
      `checkout:` reflog recency, then by commit date;
    - the original's paging cursor and `filter: "worktree"` work the same way.
  - A plain folder (phase 12) answers as the original does: no worktrees, no branches, and
    `main` as the default branch.
- **Goes to the original:**
  - `refresh: true`, whose fetch TTL lives in the original;
  - a cursor or limit this host would not write;
  - a query when a branch name is not ASCII;
  - input keys zod would strip;
  - a missing folder, a project not set up, and calls without the secret.
- **Fixtures:**
  - Projects on the git fixture: the main clone, with a worktree on `wt-branch`, a prunable
    worktree whose folder was removed, and a detached one. Also the unborn repo and the detached
    clone.
  - Workspace rows matched by path, matched by branch, and archived.
  - Each row's branch is the one checked out there. The host's pull request sweep rewrites a
    row whose branch differs, which made the first recording disagree with itself.
  - No call asks for `refresh`: its `git fetch` moved `origin/main` partway through the
    recording.
- **Results:**
  - [wave3a2.calls.jsonl](../../app-rs/cases/wave3a2.calls.jsonl) holds 22 calls, 22 of 22
    against both hosts. 14 were answered in Rust and 8 forwarded as designed.
  - Every wave, recorded fresh: 667 of 667 against the original and 667 of 667 against the
    front door.
- **From the review** (one round), each followed by 22 of 22 again:
  - the recency rule also stops at U+2028 and U+2029, as JavaScript's `.` does;
  - the next cursor is computed without overflow;
  - refs are deduplicated through a map, not a scan per ref;
  - the archived fixture row points at a folder that does not exist, so the host's start
    does not finish its delete.
- **Not ported:**
  - `project.findByPath` and `project.detectExternalWorktrees` move to a third part: the first
    walks cloud remotes, the second scans the home folder for other tools' worktrees.
  - `workspaceCreation.searchRemoteBranches` calls `gh api` and moves to wave 5, with the other
    GitHub calls. Removed from host-service on 2026-12-22 (D-112).

### 3a, third part: finding a project by path, and other tools' worktrees

Merged in [#154](https://github.com/viko-nexus/organon/pull/154).

- **Ported:**
  - `project.findByPath` ([project.rs](../../app-rs/crates/host/src/procedures/project.rs)), its
    local cases:
    - a folder that is not a repository answers `needsGitInit` with the repositories two levels
      below it, as `findChildRepos` lists them (at most 200, dot folders and `node_modules`
      skipped, sorted as JavaScript sorts strings);
    - a repository whose git root is a live project answers that project as the one
      `local-path` candidate, with `matchesExpected` when `walkAllRemotes` and
      `expectedRemoteUrl` name its GitHub remote;
    - a repository with no project, without `walkAllRemotes`, answers no candidates.
  - `project.detectExternalWorktrees`
    ([external_worktrees.rs](../../app-rs/crates/host/src/procedures/external_worktrees.rs)):
    - the same eight tool folders as `sources.ts` are scanned below the home folder, to the same
      depth and entry limit;
    - each worktree's repository comes from its `.git` pointer and `commondir`, and a
      repository inside a tool's own clone folder is skipped;
    - `git worktree list --porcelain` keeps the worktrees that have a branch, are not bare or
      prunable, and that no workspace tracks;
    - worktrees and repositories are sorted as the original's `localeCompare` sorts them.
- **Goes to the original:**
  - `walkAllRemotes` without a local project, which asks the cloud;
  - a path that is not an absolute, readable folder (the original's `BAD_REQUEST`);
  - a folder git refuses while a `.git` entry is in it or above it (the original may answer
    `FORBIDDEN` there);
  - a remote URL or a file name that is not ASCII or UTF-8;
  - a scan longer than 4 seconds, which the original runs in its worker;
  - input keys zod would strip, and calls without the secret.
- **Fixtures**, in the isolated host's home:
  - found: worktrees of the main clone in Conductor's and T3 Code's folders and at Claude
    Squad's single level;
  - not found: a detached worktree, one a workspace row tracks, and one whose repository is a
    clone in Conductor's `cloud-workspaces`;
  - the detached clone's project has a GitHub URL, so `matchesExpected` is tested both ways.
- **Results:**
  - [wave3a3.calls.jsonl](../../app-rs/cases/wave3a3.calls.jsonl) holds 18 calls, 18 of 18
    against both hosts. 10 were answered in Rust and 8 forwarded as designed.
  - Every wave, recorded fresh: 685 of 685 against the original and 685 of 685 against the
    front door.
- **From the review** (one round), followed by 18 of 18 again:
  - a `.git` pointer or `commondir` that is not UTF-8, or a repository path that is not, now
    sends the scan to the original. Node reads such bytes with U+FFFD, and the first version
    skipped that worktree where the original may list it.
  - Kept, as a known gap: the original's worker runs `git worktree list` with the login
    shell's environment (`getStrictShellEnvironment`), and the Rust host runs it with
    host-service's own, which `findByPath`'s `rev-parse` also uses. The porcelain output can
    differ only if the login shell sets `GIT_*` variables or puts another git first on `PATH`.

### 3b: project settings

Merged in [#155](https://github.com/viko-nexus/organon/pull/155).

- **Ported** ([project_settings.rs](../../app-rs/crates/host/src/procedures/project_settings.rs)):
  - `project.update`, `setIcon` and `setColor` write as `updateLocalProject` does: the column and
    `updatedAt`, on a live project. They answer the project's snapshot (`toProjectSnapshot`, whose
    name falls back to the folder name, then the id). Once the write has committed, the bridge
    sends `project:changed` (`updated`), so the original broadcasts the same event it sends after
    its own write. If the bridge cannot be reached, the write stands, the answer is the same, and
    the front door logs the lost event.
  - `setWorktreeBaseDir`, `setNamingInstructions`, `setSparseCheckoutPaths` and
    `setBranchPrefix` write their column only. The original sends no event for them and does
    not bump `updatedAt`, so neither does Rust.
  - A missing or deleted project answers the original's `NOT_FOUND`, with its message
    (`setBranchPrefix` names the project id). A relative worktree folder answers its
    `BAD_REQUEST` before the project is looked up, as the original does.
- **Goes to the original:**
  - input zod refuses: an empty name, an icon that is not an image data URI or is over
    256 KiB, a color that is not `#rrggbb`, naming instructions over 2000 characters, an
    unknown branch prefix mode, a missing `mode`;
  - sparse folders the original refuses (`..`, a leading `-`, more than 200);
  - the three event writes when the front door has no bridge;
  - calls without the secret.
- **The harness:** `run-original-host.sh` takes `ORGANON_APP`, another build to record from.
  The installed Organon predates the bridge (3-0 was merged, not installed), so its
  `/front-door/bridge` answers 404 and the first replay missed the six `project:changed` events.
  This wave records from a build in `release-next` that is not installed.
- **Results:**
  - [wave3b.calls.jsonl](../../app-rs/cases/wave3b.calls.jsonl) holds 36 calls, with
    [wave3b.effects.json](../../app-rs/cases/wave3b.effects.json) comparing the `projects` rows and
    the `/events` messages. Recorded from the `release-next` build: 36 of 36 against both hosts.
    26 were answered in Rust and 10 forwarded as designed.
  - This is the first live check of the bridge (3-0): each of the six event writes reached the
    original, which broadcast the same `project:changed` as after its own write.
  - Every wave, recorded fresh from the same build: 721 of 721 against the original and 721 of
    721 against the front door.
- **From the review** (one round), followed by 36 of 36 again:
  - Fixed: lengths are counted in code points, as zod 4.6.6 counts them
    (`$ZodCheckMaxLength` in the installed package's `zod/v4/core/checks.js`, lines 271-273;
    not in this repository, so no link), not in UTF-16 units. 2000 emoji as naming instructions now write in
    Rust instead of going to the original; a unit test covers it.
  - Kept: when the bridge cannot be reached after the write committed (the original
    restarting, say), the `project:changed` event is lost and the answer is still a success,
    since the write stands. The desktop refetches `project.list` every 30 seconds as a
    fallback ([useHostProjects.ts L31](https://github.com/viko-nexus/organon/blob/643bcd840/app/apps/desktop/src/renderer/hooks/host-projects/useHostProjects/useHostProjects.ts#L31),
    used at L110), so the sidebar catches up without a reload. A queue that resends lost
    messages can come with wave 4a, when the event bus itself moves.

### 3c, first part: git index writes

Merged in [#156](https://github.com/viko-nexus/organon/pull/156).

- **Ported** ([git_write.rs](../../app-rs/crates/host/src/procedures/git_write.rs)):
  - `git.stageFile`, `unstageFile`: `git --literal-pathspecs add -A|reset HEAD -- <paths>`,
    with the rename's old path when it differs (`resolveStagingTargetPaths`).
  - `git.stageAll`, `unstageAll`, `discardAllUnstaged`: the same commands as the original.
  - `git.discardChanges`: an untracked file (simple-git's `not_added`) is removed, anything
    else is checked out from `HEAD`.
  - `git.discardAllStaged`: the original's plan per staged file (reset and delete an add, a
    copy or a rename's new path, check out a rename's old path and everything else from
    `HEAD`). The rename's old path is read as simple-git reads it (`/^(.+)\0(.+)$/`).
  - `git.setBaseBranch`: `branch.<current>.base` set or unset with `gitConfigWrite`'s retries
    on `.git/config.lock`; a detached HEAD answers the original's `PRECONDITION_FAILED`.
  - After each write but `setBaseBranch`, the bridge marks the workspace's git status as
    changed, as `invalidateStatus` does.
- **How git runs:** with this host's environment, which the desktop builds from the user's
  shell as it does host-service's
  ([host-service-coordinator.ts L1341](https://github.com/viko-nexus/organon/blob/ae966891f/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1341),
  [shell-env.ts L176](https://github.com/viko-nexus/organon/blob/ae966891f/app/apps/desktop/src/lib/trpc/routers/utils/shell-env.ts#L176)),
  plus what `createGitEnvResolver` pins: `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`,
  `GIT_TERMINAL_PROMPT=0`. A command fails as simple-git fails it: a non-zero exit with
  something on stderr.
- **Goes to the original:**
  - a git command that fails, except in `discardAllStaged` once it has started writing. Each
    of the other writes either changes nothing when it fails or runs the same commands again
    from where it stopped, so the original gives its own error (a stale `oldPath`, a file not
    in `HEAD`);
  - unsafe paths, input zod refuses, a workspace that is missing or not a git workspace, the
    writes when the front door has no bridge, calls without the secret.
- **Fixed on the way:** the git reads ported in wave 1 (`listBranches`, `getBaseBranch`,
  `getDiff` and the rest) did not apply phase 12's check (`resolveGitWorktreePath`, D-77):
  a workspace on a plain folder got a Rust answer where the original answers
  `PRECONDITION_FAILED`. They now go to the original there.
- **The harness:** a `.git` folder inside a watched folder is read by git (HEAD, the refs,
  `ls-files -s`, the local config), and a git read that fails is an error. Its `index`,
  `objects` and `logs` are not compared by their bytes: the index holds file times and inode
  numbers that every restore changes, objects are named by the content the index and refs
  name, and the reflogs hold times. Everything else in it (`config`, `info/exclude`, a lock
  left behind) is still compared by its bytes. A `.git` folder git does not take as a
  repository, such as wave 2b's `git-repo/.git` with only `info/exclude`, is compared by its
  bytes as before.
- **Not in this part:** `commit` (it runs the user's hooks) comes next. `checkoutBranch` and
  `renameBranch` first cancel the workspace naming job, which lives in the original's memory,
  and reach the remote (`fetch`, `ls-remote`); they move with 3d.
- **Results:**
  - [wave3c1.calls.jsonl](../../app-rs/cases/wave3c1.calls.jsonl) holds 33 calls over a
    repository with every kind of change, a detached clone and a plain folder, recorded from
    the `release-next` build: 33 of 33 against both hosts. 20 were answered in Rust and 13
    forwarded as designed.
  - Every wave, recorded fresh from the same build after the review fixes: 754 of 754 against
    the original and 754 of 754 against the front door.
- **From the review** (one round), followed by 33 of 33 again and wave 2b 56 of 56:
  - Fixed: `discardAllStaged` no longer hands a failure to the original once it has written.
    Its plan comes from the status, so after a partial write the original would plan less and
    report success with an added file left on disk. The failure is answered as the original
    answers it: simple-git's text (stdout, then stderr) as `INTERNAL_SERVER_ERROR`, and
    `FORBIDDEN` with `inaccessiblePathMessage` where `permissionDeniedMiddleware` turns a
    refused permission into one. Node words other fs errors its own way; that text is
    approximated.
  - Fixed: the harness change above, which first left the rest of `.git` and git's exit codes
    out of the comparison.
  - Kept, the original's own behavior: simple-git trims each status record, so a file name
    ending in a space is read without it, and `rm` follows a symlinked folder in a path. Both
    are carried over as they are; fixing them is a change to both hosts.
  - Kept: a status mark that cannot reach the bridge is logged and the write still answers
    success. The original's `GitWatcher` also marks the status when `.git` or the worktree
    changes ([app.ts L189-199](https://github.com/viko-nexus/organon/blob/ae966891f/app/packages/host-service/src/app.ts#L189-L199)).

### 3c, second part: commit

Merged in [#157](https://github.com/viko-nexus/organon/pull/157).

- **Ported** (`git_write::commit` in
  [git_write.rs](../../app-rs/crates/host/src/procedures/git_write.rs)): `git.commit` runs
  `gitCommitTask`'s steps: `add -A` when `stageAll` (default true), `diff --cached
  --name-only` (nothing staged answers the original's `BAD_REQUEST` "Nothing to commit"),
  `commit -m <message>` with the message trimmed as zod trims it, and `rev-parse HEAD`. The
  user's hooks run as they do for the original. After a commit, the bridge marks the git
  status.
- **Failures:**
  - `add` or `diff` failing goes to the original: nothing was committed and no hook ran.
  - `commit` failing, a hook's refusal included, is answered here with simple-git's text as
    the worker pool passes it on (`INTERNAL_SERVER_ERROR`, or `FORBIDDEN` for a refused
    permission). It is not handed on: the hooks have run, and running them again could
    answer differently, as a hook that fixes files and fails once does.
  - Past 60 seconds the git process is killed and the call answers the pool's
    `[host-worker] Task "git/commit" timed out after 60000ms`.
- **Goes to the original:** a message that is blank once trimmed, a `stageAll` that is not a
  boolean, a workspace that is missing or not a git workspace, no bridge, no secret.
- **The harness:** both hosts commit with one fixed date, so a commit's hash is the same on
  both and is compared as it is, not normalized. The original's git takes its environment from
  a login shell (`getToolEnvironment`), so `prepare-recording.sh` writes the dates into the
  scratch home's `.zshenv` and `.bash_profile`; `replay-waves.sh` gives the front door the
  same two variables. The fixture repositories name their author.
- **Results:**
  - [wave3c2.calls.jsonl](../../app-rs/cases/wave3c2.calls.jsonl) holds 12 calls: a commit of
    everything, of the staged changes only, nothing to commit on the detached clone, a commit
    whose `pre-commit` hook leaves a file, one whose `commit-msg` hook refuses it, and the
    refusals. 12 of 12 against both hosts, with the same commit hashes. 6 were answered in Rust
    and 6 forwarded as designed.
  - Every wave, recorded fresh after the review fixes: 766 of 766 against the original and 766
    of 766 against the front door.
- **From the review** (one round), followed by 12 of 12 again:
  - Fixed: git never sees `HOST_SERVICE_SECRET`, `AUTH_TOKEN` or `BROWSER_BRIDGE_SECRET`.
    host-service runs git with its login shell's environment (`createGitEnvResolver`), not its
    own, so a repository's hooks cannot read them there; the Rust host now removes the three
    from every git it starts (`git_binary::command`), reads included. The rest of the
    environment still differs: the Rust host passes its own (the desktop's, built from the
    user's shell), the original a fresh login-shell snapshot plus `GIT_ASKPASS` for a remote
    with a token. Building git's environment as the original does is the first step of 3d,
    which needs the credentials for `push` and `fetch` anyway.
  - Fixed: a message holding a NUL goes to the original before anything runs; no argument can
    carry it.
  - Fixed: the fixture's `commit-msg` hook prints a line before refusing, so the error text
    is checked as stdout, then stderr. That order is simple-git's (`Buffer.concat([...stdOut,
    ...stdErr])` in its bundled `dist/index.cjs`), and the recording shows it:
    `"checking message\ncommit-msg: refused\n"`.
  - Kept, the original's own bug: a `git commit` that fails with nothing on stderr (a hook that
    exits 1 silently) is a success for simple-git, so both hosts answer success with the
    previous `HEAD`. Fixing it changes both hosts.
  - Kept: when the host-worker bundle is missing, the original runs the task inline, adds
    ` (inline)` to the timeout text and lets git run on. Released builds carry the bundle.

### 3d, first part: git's environment, push and fetch

Merged in [#158](https://github.com/viko-nexus/organon/pull/158).

- **git's environment** ([git_env.rs](../../app-rs/crates/host/src/git_env.rs)): every git
  write in the Rust host, wave 3c's included, now runs with the environment host-service gives
  git (`createGitEnvResolver` with `LocalGitCredentialProvider`):
  - the user's login shell's environment (`getToolEnvironment`): an interactive login shell
    started from the same minimal environment in `HOME`, read between the same delimiters,
    kept 60 seconds; this process's environment with the macOS `PATH` repaired when it fails;
  - `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `LC_ALL=C`;
  - for an https `origin`, `GIT_ASKPASS` with the host's token: this process's `GH_TOKEN`
    or `GITHUB_TOKEN` for github.com, then `git credential fill`, then `gh auth token` for
    github.com; a token kept 5 minutes, a failed lookup not kept; the askpass script is the
    same, created owner-only from the start;
  - a repository's `origin` URL kept 5 minutes.
  - Calls that miss the same entry at once share one lookup, as the original's in-flight
    promises do; a slow lookup for one repository or host never holds up another's.
  - git itself: `command_with_env` (`gitLaunch(env)`) uses the direct developer-tools git only
    when the environment holds the same values the shim reads (`PATH`, `DEVELOPER_DIR`,
    `SDKROOT` and the rest) as the environment the direct git was found for; otherwise plain
    `git`, and the shim chooses for that environment. The host's three private values are
    still removed from every git and credential lookup.
- **Deliberate differences:**
  - A snapshot past its 60 seconds is answered while a new one is read in the background, and
    kept when that read fails. host-service's status polls keep its own cache warm; this host's
    writes alone would pay a login shell (about 0.5 s with the owner's shell files) on the first
    write after each idle minute.
  - The login shell is not started when the host has a controlling terminal (Organon started
    from a terminal). host-service starts it with `setsid`; that needs unsafe code, which the
    crate forbids, and an interactive shell in the host's session would stop on that terminal
    or take it over. The host's own environment, which came from that terminal, is used.
  - The account's shell is read with `id -P` (`os.userInfo().shell`).
- **Ported** ([git_remote.rs](../../app-rs/crates/host/src/procedures/git_remote.rs)):
  - `git.fetchBranches`: `gitFetchBranchesTask`, the branches `git switch` already resolves
    skipped when `missingOnly`, `git fetch origin <branches>`; the status mark when something
    was fetched.
  - `git.push`: `gitPushTask`'s choice of target: a plain `git push` when the upstream has the
    branch's name, the linked pull request's head when the upstream names it, otherwise
    `push --set-upstream <remote> HEAD:refs/heads/<branch>` to the configured remote, `origin`
    or the first one; `BAD_REQUEST` for a detached `HEAD` or no remote.
  - A failed fetch or push is answered here, never handed on: it would reach the remote again,
    and a push has run the `pre-push` hook and may have moved refs. The answer is the
    original's: `rethrowEnvironmentalGitError`'s classes (a refused push is
    `PRECONDITION_FAILED`, an environment failure carries `gitEnvironment` and its reason),
    else simple-git's text as `INTERNAL_SERVER_ERROR` or `FORBIDDEN`; past 120 seconds the
    pool's `[host-worker] Task "git/push" timed out after 120000ms`.
  - Reading the refs for `missingOnly` failing goes to the original: nothing was fetched.
- **The harness:** `prepare-recording.sh` builds a bare origin in the scratch folder and
  clones of it. The https clone pushes to the bare origin through `pushInsteadOf`, its token
  comes from a credential helper the scratch home's git config scopes to that host, and its
  `pre-push` hook writes what it sees of git's environment into the worktree, so both hosts'
  are compared: the pinned values, `HOME`, `SHELL`, `PATH`, the commit date from the login
  shell, the askpass answers, and that the host's private values are absent.
  `replay-waves.sh` points both hosts' `TMPDIR` into the scratch folder, where the askpass
  scripts land, and no longer passes the commit dates to the front door: its git reads them
  from the login shell now, as the original's does.
- **Results:**
  - [wave3d1.calls.jsonl](../../app-rs/cases/wave3d1.calls.jsonl) holds 24 calls: a push that
    publishes a branch, a plain push, one a `pre-push` hook refuses, one the remote rejects,
    a detached `HEAD`, no remote, the https push, fetches of a missing branch, of known ones,
    of none, of one origin lacks, with no origin, and the refusals. 24 of 24 against both
    hosts; 14 answered in Rust, 10 forwarded as designed.
  - wave3c2 12 of 12 again, its commit hashes equal with the dates now from the front door's
    login shell.
  - Every wave, recorded fresh: 790 of 790 against the original and 790 of 790 against the
    front door (22 waves). After the review fixes, waves 3c1, 3c2 and 3d1 again: 33, 12 and 24
    of each, against both hosts.
- **From the review** (one round):
  - Fixed: without `setsid` an interactive login shell stops when the host has a controlling
    terminal (above), and each git write then waited the 8 s limit, twice.
  - Fixed: each cache had one lock held across its slow lookups, so a stalled
    `git remote get-url` in one repository or an unanswered keychain prompt for one host held
    up every git write; failed lookups also ran one after another. Each key now has its own
    lookup, shared by the callers that arrive while it runs.
  - Fixed: `command_with_env` used the direct git found for the host's environment whatever
    the login shell set; it now checks the values the shim reads.
  - Fixed: a repository folder that is gone is not kept as having no remote for 5 minutes;
    `id -P` has a limit.
  - Fixed: the first write after an idle minute paid a login shell (the snapshot is now read
    again in the background, above).
  - Kept: when a folder vanishes between the workspace check and git, the Rust host answers
    simple-git's `NOT_FOUND`; the original, on a cold cache, throws while it resolves the
    environment and answers `INTERNAL_SERVER_ERROR`. A race only.

### 3d, second part: branch checkout and rename

Merged in [#159](https://github.com/viko-nexus/organon/pull/159).

- **The naming job:** both procedures first cancel the workspace's naming job and wait for a
  branch rename it is committing
  ([cancelAndWaitWorkspaceTitleCommit](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/workspaces/workspace-title-jobs.ts#L73)). The job
  lives in host-service's memory, so the bridge gains two messages
  ([front-door-bridge.ts](../../app/packages/host-service/src/front-door-bridge/front-door-bridge.ts)):
  - `cancelNaming` runs `cancelAndWaitWorkspaceTitleCommit`. The Rust host sends it once,
    with a 15 second limit (a naming commit renames the branch with a 10 second limit), before
    any git command. When it is refused, fails or runs out of time, the call goes to the
    original, which cancels the job itself; cancelling twice changes nothing.
  - `branchChosen` runs what
    [updateLocalWorkspace](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/workspaces/local-workspace-store.ts#L325) runs for a branch the
    user chose: the job is cancelled, and naming may still retitle the workspace but never
    rename its branch (`keepWorkspaceBranch`).
  - An installed host-service without them answers 400, so the calls go to the original.
- **Ported** ([git_branch.rs](../../app-rs/crates/host/src/procedures/git_branch.rs)):
  - `git.checkoutBranch` ([git.ts L590](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/trpc/router/git/git.ts#L590)):
    [gitCheckoutBranchTask](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/workers/tasks/git.ts#L493) refuses a dirty tree and a branch
    another worktree holds, fetches a branch neither local nor tracked from `origin` (a
    missing remote ref is not a failure), then `git switch`; the refusals answer as
    [CHECKOUT_REFUSALS](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/trpc/router/git/git.ts#L147) does, and past 120 seconds with the
    pool's timeout text. Then the row's `branch` and `updatedAt` are written, and
    `branchChosen`, `workspace:changed` and the git status mark go over the bridge, in the
    original's order. With no row, only the mark.
  - A failure while reading the status, the worktrees or the refs goes to the original: nothing
    was written. Once the fetch or the switch has run, the answer is given here. A failed row
    write after the switch also goes to the original, which finds the branch checked out and
    writes the row; if the tree changed in between it refuses it as dirty, with HEAD moved, the
    state the original's own failed write leaves.
  - `git.renameBranch` ([git.ts L536](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/trpc/router/git/git.ts#L536)): the caller's old name,
    or the row's branch when that name is gone (naming renamed it); `PRECONDITION_FAILED` when
    `ls-remote` finds it on `origin`, a failed `ls-remote` letting the rename go ahead; then
    `git branch -m` and the mark. A failed `branch --list` goes to the original; a failed
    `branch -m`, after `ls-remote` has reached the remote, is answered with git's text.
  - Every Rust git write now sets `GIT_TEST_DISALLOW_ABBREVIATED_OPTIONS=false`, as simple-git's
    `allowEnvironment` plugin does for every git it starts; a hook sees it.
- **Kept as the original has them:**
  - `renameBranch` takes `oldName` and `newName` as any string, not as `branchName`. A new
    name of `-f` turns `git branch -m <old> -f` into a forced rename of the current branch to
    `<old>`, and the branch that had that name is lost (checked with git 2.50 on 2026-11-27).
    Both hosts do the same; changing the schema changes the API (trpc-compat), so it is left
    for the owner.
  - A naming job an agent event queues during a checkout can commit between the row write and
    `branchChosen`. The original has the same gap for the whole worker task; the bridge adds
    one round trip to it.
- **The harness:**
  - `prepare-recording.sh` builds `g3d2`: a clone of a bare origin with a local branch, a
    tracked one, one origin made after the clone and a second worktree that holds a branch; a
    dirty clone; one whose origin is gone; a folder whose row names a branch but holds no
    repository; a clone on a branch never pushed; and a repository with no remote.
  - The isolated original links Claude's agent memory into every worktree workspace when it
    starts ([shareClaudeContextForWorktrees](https://github.com/viko-nexus/organon/blob/ae79bc1577ff970f2f3a179df783c47e71ea4ac7/app/packages/host-service/src/trpc/router/workspace-creation/shared/share-claude-context.ts#L134)).
    A fixture it reached while a wave recorded changed under the recording, so
    `replay-waves.sh` now waits until it has reached the fixtures in the scratch folder.
  - The workspaces table is not compared (the original syncs other fixtures' `head_sha` in the
    background, as in earlier write waves); the `workspace:changed` event, read from the row
    after the write, carries the branch and `updatedAt`. The held worktree's index under
    `.git/worktrees/held` holds file times and is compared by its bytes, so the harness marks
    it as noise in the two calls that switch that worktree.
- **Results:**
  - [wave3d2.calls.jsonl](../../app-rs/cases/wave3d2.calls.jsonl) holds 28 calls: checkouts of
    a local branch, a tracked one, one fetched first, the current one, one on neither side, one
    another worktree holds, from a dirty tree, from a lost origin (unknown and known branch),
    from a folder with no repository, of the second worktree onto its own and another branch;
    renames of a branch never pushed, of one on origin, of a name naming renamed, onto a name
    that exists, with no remote, from an empty name; and the refusals. Recorded from the
    `release-next` build made from this branch: 28 of 28 against both hosts; 17 answered in
    Rust, 11 forwarded as designed.
  - Every wave, recorded fresh: 818 of 818 against the original and 818 of 818 against the
    front door (23 waves). After the review fixes, waves 3d2 and 3d1 again: 28 and 24 of each,
    against both hosts.
  - Tests: 165 in the crate's library, the bridge's 10 in host-service.
- **From the review** (one round):
  - Fixed: a `cancelNaming` that ran out of time was sent a second time and waited on the same
    commit again, up to 30 s before the original took the call; it is now sent once.
  - Fixed: the comment on a failed row write after the switch claimed more than the original
    does (above); the tests' bare origins, this part's and 3d first part's, were left in the
    temporary folder.
  - Added: a read that fails after the cancel goes to the original; a single try is not
    repeated.
  - Kept: the order "cancel, then git" was already shown: with the cancel refused, `HEAD` and
    the branches are as they were.
  - Kept as the original has them: the `renameBranch` schema and the naming gap (above).

### 3e: the parts

Read at [`da89bac2d`](https://github.com/viko-nexus/organon/tree/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project).

| Part | Procedures | Why apart |
|---|---|---|
| 3e, first part | `project.create` (`empty`, `folder`, `importLocal`), `project.initializeGit` | local folders and git only |
| 3e, second part | `project.create` (`clone`, `template`), `project.setup` | they reach a remote, with git's credentials |
| 3e, third part | `project.restore` | it brings workspaces back; `project.purge` and `workspaceCreation.adopt` moved (below) |
| after wave 4 | `project.remove` | [softDeleteProject](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/projects/project-deletion.ts#L49) runs each workspace's teardown script and stops its terminals ([stopWorkspace](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/projects/project-deletion.ts#L96)), which wave 4 moves |

### 3e, first part: projects from a folder

Merged in [#160](https://github.com/viko-nexus/organon/pull/160).

- **Ported** ([project_create.rs](../../app-rs/crates/host/src/procedures/project_create.rs)):
  - [`project.create`](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/project.ts#L613) in three modes:
    - `empty` ([createFromEmpty](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/handlers.ts#L217)): the name made a
      folder name (`dirNameForEmpty`); the parent made when missing and the new folder
      claimed alone, so a folder already there is never taken; then `git init
      --initial-branch=main` (plain `git init` when that fails) and the empty first commit
      with no hooks and no signing ([scaffoldCommitArgs](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L180)),
      or with `initGit: false` the folder alone, by its real path;
    - `folder` ([createFromFolder](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/handlers.ts#L150)): a repository
      adopted ([adoptLocalRepo](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L348): its top
      folder, the empty first commit on an unborn branch, the GitHub remote, `origin` first),
      any other folder kept as it is;
    - `importLocal`: a repository adopted, or with `initIfNeeded` a folder made one in place
      ([initLocalRepoInPlace](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L372)).
    - Then the row `persistLocalProject` inserts and `project:changed` over the bridge. For a
      folder or an import, a live project that has the folder already is answered as it is,
      with `created: false` and no event ([persistExistingFolder](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/handlers.ts#L187)).
  - [`project.initializeGit`](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/handlers.ts#L262): `git init` in place
    or the repository adopted, then the checked-out branch (read with git's resolved
    environment, `ctx.git`) given to the live local workspaces with no branch, oldest first,
    with `branchChosen` and `workspace:changed` for each, as `updateLocalWorkspace` sends
    them.
  - git runs with this process's environment, as `createUserSimpleGit(path)` without an
    `env` runs it.
- **Only the way through is answered in Rust.** Every refusal (a name with no folder name, a
  relative or missing path, a path inside `.git`, a folder already there, a project not set up
  or inside another repository, a detached `HEAD`, a failed git step or row write) goes to the
  original, which gives its own answer. Each comes before any write, or after a write the
  original's own run repeats to the same end:
  - a folder claimed for an empty project is removed first;
  - `git init` in place and the empty first commit are what the original finds done: it adopts
    the repository, and on an unborn branch commits again, with the same failure if it fails.
  - `clone` and `template` go to the original (second part).
- **Kept:** a folder whose project is deleted goes to the original, which restores the project
  and its workspaces (third part).
- **The harness:**
  - `prepare-recording.sh` builds `g3e`: a folder for new projects, a plain folder, a
    repository with a GitHub `origin` and another remote, an unborn one, a folder inside a
    repository, folders a live and a deleted project have, and projects for
    `initializeGit`: a plain folder with local workspaces (two with no branch, one with a
    branch, an archived one, a worktree), a repository, a folder inside a repository, a folder
    that is gone, a deleted project.
  - A project's first commit runs with each host's own environment, not the login shell's, so
    `replay-waves.sh` now gives both hosts the fixed commit dates, and the scratch home's git
    config names an author: the commit is the same on both. git writes that use the login
    shell still read the dates from it.
  - Repositories under `noident` get an empty author name through an `includeIf`, so their
    first commit fails: those calls show the original answering, and leaving, what it would
    have after Rust's own try (no folder for an empty project, an unborn repository after an
    import or `initializeGit` in place). A symlinked parent shows the joined path a new
    repository keeps and the real path a plain folder keeps.
  - The scratch folder is named by its real path (`pwd -P`), as git and the folder mode name
    it.
- **Results:**
  - [wave3e1.calls.jsonl](../../app-rs/cases/wave3e1.calls.jsonl) holds 41 calls: empty projects
    with and without git, under missing parents, a non-normalized and a symlinked parent; the
    refusals (no folder name, a folder already there, a parent that is a file, bad input);
    folders as they are (plain, a repository with remotes, unborn, inside a repository, one a
    live or a deleted project has, a file, a missing path, a relative one, one inside `.git`);
    imports (with and without `initIfNeeded`, relative); a clone (forwarded); `initializeGit`
    on each kind of project; the three with no author; and the refusals. 41 of 41 against both
    hosts; 17 answered in Rust, 24 forwarded as designed.
  - Every wave, recorded fresh before the review fixes: 818 of 818 against the original and 818
    of 818 against the front door (wave0 to wave3d2). After the review fixes: wave3e1 41 of 41,
    and waves 3c2 and 3d1 (which read the scratch home's git config and the commit dates) 12
    and 24 of each, against both hosts.
  - Tests: 177 in the crate's library.
- **From the review** (one round):
  - Fixed: `Bridge::publish` sent every message in one request, and the bridge takes at most
    100; `initializeGit` on a project with more than 50 local workspaces with no branch would
    have lost their events. It now sends them in batches of 100.
  - Fixed: an `importLocal` with a relative path was read against this process's working
    folder; it goes to the original now, as the other modes' relative paths do.
  - Added: the calls with no author (the paths that write, then forward), the symlinked parent,
    the relative import; the scratch folder by its real path.
  - Checked: the `workspace:changed` events carry each workspace's new branch, the older one
    first, which is what shows the workspace writes while the table is not compared.
  - Kept: a forwarded create and a Rust create of the same folder at the same moment can both
    insert a row (the original checks and inserts in two statements, and `repo_path` is not
    unique). Not new.

### 3e, second part: projects from a remote

Merged in [#161](https://github.com/viko-nexus/organon/pull/161).

- **Ported** ([project_clone.rs](../../app-rs/crates/host/src/procedures/project_clone.rs)):
  - [`project.create`](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/project.ts#L613) in two more modes:
    - `clone` ([cloneRepoInto](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L559)): the
      folder named by the GitHub repository, or by the URL (`deriveCloneDirectoryName`);
      the parent made when missing and the folder claimed alone; `git clone -- <url>
      <folder>` with what `getCredentials(url)` gives (`git_env::for_remote`: the login
      shell's environment, `GIT_TERMINAL_PROMPT=0`, an askpass for an https remote with a
      token); then the repository checked against the GitHub URL's `owner/name`
      ([resolveMatchingSlug](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L398), the first
      commit made on an unborn branch) or adopted; then the row and `project:changed`;
    - `template` ([cloneTemplateInto](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/resolve-repo.ts#L493)):
      a shallow clone, its `.git` removed, `git init`, `git add .` and one commit with no
      hooks and no signing, so the project has no remote.
  - [`project.setup`](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/project.ts#L696):
    - `clone`: a project this host has answers its folder when the parent names the same
      one; one it does not have is cloned from `origin.repoCloneUrl` and kept under the id
      it was given ([persistLocalProject](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/trpc/router/project/utils/persist-project.ts#L14));
    - `import`: the folder checked against `origin.repoCloneUrl` or adopted; refused when
      another live project has it, or when the project would move without `allowRelocate`;
      answered as it is when the project has it already; otherwise the row written (`created`
      or `updated`, the name from `origin`, else the row's, else the folder's) and the live
      local workspaces moved to the folder, oldest first, each with `workspace:changed`.
- **What is answered in Rust:**
  - The way through, and a failed clone. Sending a failed clone on would reach the remote a
    second time, so after the claimed folder is removed it is answered as the original
    answers it: `Failed to clone repository: <git's text>` (`BAD_REQUEST`), or git's
    environmental classes (`rethrowEnvironmentalGitError`); for a template, git's text
    (`classifyGitFailure`), and a failed commit as `asInitialCommitTrpcError`.
  - Every other refusal goes to the original, before any write or after the claimed folder is
    removed: a folder already there, a parent that is a file or relative, a source git reads
    as a relative path (git's `is_url` rule), a URL with no folder name, a slug that does
    not match, a first commit that fails, git tools that are missing, a row that is not
    written. The original then clones again to its own end.
  - A deleted project goes to the original, which restores it first
    ([restoreProject](https://github.com/viko-nexus/organon/blob/da89bac2d4f0722f63cd5fdd325bb0d73b9e9007/app/packages/host-service/src/projects/project-deletion.ts#L152), third part).
- **A clone the client leaves:** the desktop aborts `project.create`'s clone when the dialog
  closes, and the original's `signal` kills git, removes the folder and writes no project.
  Procedures now get that signal too (`Caller.gone`, done when the answer stream is dropped):
  the clone is stopped, the folder removed, nothing written. Checked live against a remote
  that never answers: during the call the folder and `git clone` are there; 0.5 s after the
  client's abort, neither is, and no project row. Only `create`'s clone takes it, as in the
  original; `template` and `setup` take no signal there. A call the front door forwards
  still does not pass an abort on to host-service (since Milestone A).
- **Kept:**
  - git runs the clone in this process's working folder, as host-service runs it in its own.
    A source that is a relative path goes to the original.
  - A template with no files makes a project with no commit: `git commit` exits 1 with
    nothing on stderr, which simple-git takes as success. Both hosts do the same.
  - No https GitHub clone in the harness: Apple's git reads the macOS keychain
    (`osxkeychain`), so the replay would write the owner's real GitHub token into the scratch
    folder. The token path is covered by `git_env`'s tests.
- **The harness:**
  - `prepare-recording.sh` builds `g3e2`: bare repositories reached through `insteadOf` in
    the scratch home's git config (`git@github.com:organon-fixture/`, and
    `https://` and `http://git.example.test/templates/`), so nothing reaches the network; a
    taken folder, a symlinked parent, a folder with no author name, and projects set up
    already, deleted, to move with their local workspaces, and one that has a folder another
    project asks for.
  - The `workspaces` table stays left out of the comparison: the original writes `head_sha`
    of other fixture workspaces in the background. The moves show in the
    `workspace:changed` events, which carry each row as written.
- **Results:**
  - [wave3e2.calls.jsonl](../../app-rs/cases/wave3e2.calls.jsonl) holds 64 calls: clones
    (GitHub and local sources, an empty repository, a missing one, a taken folder, a missing
    or symlinked or normalized parent, a file as parent, relative sources and parents, no
    folder name, no author), templates (https, http, `HTTP`, missing, empty, no author, a
    symlinked parent, a taken folder), and `setup` (clone new, set up already, another
    parent, no origin, no URL, a non-GitHub URL, a deleted project, a failed clone; import
    new, moved with and without `allowRelocate`, unchanged, taken by another project, a
    matching and a non-matching GitHub URL, unborn, a subfolder, relative, missing, a file,
    bad input, no auth). 64 of 64 against both hosts; 30 answered in Rust, 34 forwarded as
    designed.
  - Every wave, before the review fixes: 913 of 913 against the original and 913 of 913
    against the front door (wave0 to wave3e2). After the review fixes: 923 of 923 on both, 25
    waves.
  - Tests: 186 in the crate's library.
- **From the review** (one round):
  - Fixed: a clone the client left ran on and wrote its project (above).
  - Fixed: `foo/bar://x` was taken as a URL; git reads it as a relative path.
  - Fixed: an empty `repoCloneUrl` on `import` went to the original; it adopts the folder,
    as the original's falsy check does.
  - Added: the symlinked parent, `http` and `HTTP` templates, a normalized parent, a taken
    folder and a relative parent for `setup`, empty URLs.
  - Kept: the `workspaces` table and the https GitHub clone (above).

### 3e, third part: projects restored

Merged in [#169](https://github.com/viko-nexus/organon/pull/169).

- **Ported** ([project_clone.rs](../../app-rs/crates/host/src/procedures/project_clone.rs)):
  [`project.restore`](https://github.com/viko-nexus/organon/blob/2130b729c/app/packages/host-service/src/trpc/router/project/project.ts#L863)
  ([restoreProject](https://github.com/viko-nexus/organon/blob/2130b729c/app/packages/host-service/src/projects/project-deletion.ts#L152)): the
  project's `deleted_at` and `deleted_by_user_id` cleared, and the workspaces deleted with it
  (archived at the project's `deleted_at`, read in the original's order) brought back when they
  are local or their folder is there (`isMissingPath`), each announced as created after the
  project. A project that is not deleted answers `{ restoredWorkspaceCount: 0 }`.
- **Refusals go to the original**, before any write: a project this host does not have
  (`NOT_FOUND`), a folder another live project has now (`CONFLICT`), a folder `stat` cannot read.
- **Moved, not ported here** (scoped down 2026-11-27 and reported to the owner):
  - `workspaceCreation.adopt`: its only caller is the v1 migration
    ([v1-migration/workspaces.ts L284](https://github.com/viko-nexus/organon/blob/2130b729c/app/apps/desktop/src/renderer/lib/v1-migration/workspaces.ts#L284)),
    and the owner's machine has no v1 data (0 v1 workspaces in `local.db`). It goes with the v1
    migration when that is removed, or at retirement.
  - `project.purge`: it broadcasts the project's tag folders as changed, which the bridge does
    not carry yet (tag folder events are wave 4), and host-service's purge sweep (every 6 hours)
    stays in TypeScript until then. Both move to wave 4c together.
- **Results:** [wave3e3.calls.jsonl](../../app-rs/cases/wave3e3.calls.jsonl) holds 7 calls: a
  project restored with a local workspace, a worktree still there, one whose folder is gone and
  one archived earlier; one whose folder another project has; one not deleted; an unknown id;
  bad input; no auth. 7 of 7 against both hosts; 2 answered in Rust. Every wave: 930 of 930
  against the original and against the front door (26 waves, wave0 to wave3e3); wave3e3 7 of 7
  again after the review fix. Tests: 187 in the crate's library.
- **From the review** (one round): fixed, a workspace is unarchived only while it is still
  archived, as `unarchiveLocalWorkspace` writes it, so a row changed between the read and the
  write is not overwritten.

## Wave 4: live parts

Surveyed 2026-11-27 at [`dd9c25b`](https://github.com/viko-nexus/organon/tree/dd9c25b010abd0b01fa6a0b1b0567166d99a8f62).

- **The event bus moves last, not first.** `/events` is a WebSocket
  ([event-bus.ts L655-L679](https://github.com/viko-nexus/organon/blob/dd9c25b010abd0b01fa6a0b1b0567166d99a8f62/app/packages/host-service/src/events/event-bus.ts#L655-L679)) whose clients also drive
  host-service's watchers through it (`git:watch`, `fs:watch`): the git watcher, the file
  watchers and the git status cache. While host-service still makes most writes, a Rust bus would
  need every event host-service emits sent to it, and its watchers driven from Rust. The bridge
  (wave 3-0) already carries Rust's writes to the original bus, and gains a kind when a part
  needs one. So the bus, the terminal layer, the port scanner and the git watcher move together
  after wave 6, when their producers have moved; that step gets the E2E with long-running
  terminals.
- **Order:**
  1. `tagFolders.upsert` and `delete`, with a `tagFolders` bridge kind (4-1).
  2. `workspace.update`; a call with a `taskId` (the cloud `api.task.start`) goes to the
     original.
  3. `notifications.show` (a call to the desktop bridge).
  4. `project.remove` and `project.purge` (teardown and terminal disposal through the original).
  5. A read-only Rust client of the pty daemon (protocol v2) for `daemon.listSessions`.
  6. After wave 6: the terminal layer, the port scanner, the git watcher with
     `git.getStatus`/`getDiffStatsByWorkspaces`, and the bus.
- **Stopped after 4-2 (2026-11-28, the owner agreed).** Steps 3 to 5 depend on what host-service
  still holds: `notifications.show` only forwards to the desktop's browser bridge, as the
  `browser` router and `/browser` do; `project.remove` runs each workspace's teardown and stops
  its terminals; `project.purge` would leave a second purge while the 6-hourly sweep stays in
  host-service; a read-only daemon client is only useful next to the terminal layer. Porting them
  now would add bridge calls that 4-6 throws away, so they join step 6, after wave 6. Wave 5
  (GitHub and pull requests) is next.
- **Not ported:**
  - the pty daemon (`packages/pty-daemon`, Node and node-pty): it is what keeps shells alive,
    and only host-service's side of it moves;
  - `ports.subscribe`: nothing calls it;
  - `system.updateStatus`: it moves with the self-updater.
  - `pageWatch` (cloud `api.page.*` calls), `/fwd` (remote workspaces) and `/browser/*` go to
    the cloud-only check (step 5 of phase 13).

### 4-1: tag folder writes

Merged in [#171](https://github.com/viko-nexus/organon/pull/171).

- **Ported** ([tag_folders.rs](../../app-rs/crates/host/src/procedures/tag_folders.rs)):
  [`tagFolders.upsert` and `delete`](https://github.com/viko-nexus/organon/blob/dd9c25b010abd0b01fa6a0b1b0567166d99a8f62/app/packages/host-service/src/trpc/router/tag-folders/tag-folders.ts):
  - upsert merges one folder's row for the writer: their own row, else a creator-less one, is
    claimed, and a field left out keeps its stored value;
  - delete removes the writer's and the creator-less row (every row for a caller with no
    identity);
  - both answer the scope as the writer sees it, read in the order SQLite gives the original's
    query (which of two rows a caller with no identity sees depends on it).
- **The bridge** gained `tagFolders`: host-service broadcasts `tag-folders:changed` with what
  the writer sees (the store's [broadcast](https://github.com/viko-nexus/organon/blob/dd9c25b010abd0b01fa6a0b1b0567166d99a8f62/app/packages/host-service/src/tag-folders/tag-folder-store.ts#L123), now exported as `broadcastTagFolderScope`).
- **Refusals go to the original**, before any write: a scope that is not the Sessions lane or a
  live project, a tag outside ASCII (JavaScript's lower case and length are not reproduced), a
  refused name, colour or order.
- **Results:** [wave4-1.calls.jsonl](../../app-rs/cases/wave4-1.calls.jsonl) holds 17 calls:
  upserts by two users and by none (own row, claimed creator-less row, new row, a project
  scope), deletes with and without a user, an unknown and a refused scope, refused tags and
  fields, no auth. 17 of 17 against both hosts; 10 answered in Rust. Every wave: 947 of 947
  against the original and against the front door (27 waves); wave4-1 17 of 17 again after the
  review fix. Tests: 188 in the crate's library.
- **From the review** (one round):
  - Fixed: `tabOrder` took any 64-bit integer; zod's `int()` takes safe integers only, so a
    larger one goes to the original.
  - Kept: a bridge call that fails after the write leaves renderers without
    `tag-folders:changed` until they refetch, as for every Rust write since wave 3-0; a resend
    queue comes with the event bus.

### 4-2: workspace.update

Merged in [#173](https://github.com/viko-nexus/organon/pull/173).

- **Ported** ([workspace_update.rs](../../app-rs/crates/host/src/procedures/workspace_update.rs)):
  [`workspace.update`](https://github.com/viko-nexus/organon/blob/cc9b815e1/app/packages/host-service/src/trpc/router/workspace/workspace.ts#L154), as
  [updateLocalWorkspace](https://github.com/viko-nexus/organon/blob/cc9b815e1/app/packages/host-service/src/workspaces/local-workspace-store.ts#L325) writes it: the name and
  branch, `updated_at`, and the tags (the caller's own and the creator-less ones replaced, every
  tag for a caller with no identity); then `workspace:changed`. The answer is the row's cloud
  shape with the tags the caller sees.
- **Naming:** a name or branch first goes through the bridge in one call: `cancelNaming`
  (cancel the job and wait for a rename it is committing), then the new `nameChosen` (naming
  stops for a typed name) or `branchChosen` (naming keeps the chosen branch). Sent before the
  write, as the review asked: a failed call writes nothing and the original takes the call.
- **Goes to the original:** a `taskId` (linking a task calls the cloud's `task.start`), a refused
  field, a workspace this host does not have, and a workspace whose visible tags are outside
  ASCII (JavaScript's lower case is not reproduced).
- **Results:** [wave4-2.calls.jsonl](../../app-rs/cases/wave4-2.calls.jsonl) holds 15 calls: a
  name, a branch, both, tags with a user and without, a workspace another user tagged outside
  ASCII, tags by another user kept, no change, an archived workspace, a `taskId`, an unknown
  id, refused fields, no auth. 15 of 15 against both hosts; 7 answered in Rust. Every wave: 962 of
  962 against the original and against the front door (28 waves), after the review fix; wave3d2
  (which also cancels naming) 28 of 28. Tests: 189 in the crate's library.
- **From the review** (one round): fixed, the naming settle moved before the write (above), so a
  failed bridge call cannot leave a typed name under automatic naming.


## Wave 5: GitHub and pull requests

### 5-1: pull request links

Merged in [#176](https://github.com/viko-nexus/organon/pull/176).

- **Ported** ([pull_requests.rs](../../app-rs/crates/host/src/procedures/pull_requests.rs)), the
  three `pullRequests` calls that need no GitHub call:
  - [`historyByWorkspaces`](https://github.com/viko-nexus/organon/blob/6047805af/app/packages/host-service/src/trpc/router/pull-requests/pull-requests.ts#L42):
    every pull request each workspace was linked to, as
    [getPullRequestHistoryByWorkspaces](https://github.com/viko-nexus/organon/blob/6047805af/app/packages/host-service/src/runtime/pull-requests/pull-requests.ts#L459)
    reads them: the same query, the same state, review and checks fallbacks, the current link
    first and then the newest, equal ones in SQLite's order.
  - [`getLinkedWorkspace`](https://github.com/viko-nexus/organon/blob/6047805af/app/packages/host-service/src/trpc/router/pull-requests/procedures/get-linked-workspace.ts#L24):
    the live workspace linked to a pull request. The repository comes from the project's live
    remote as
    [resolveGithubRepo](https://github.com/viko-nexus/organon/blob/6047805af/app/packages/host-service/src/trpc/router/workspace-creation/shared/project-helpers.ts#L39)
    finds it (the project's remote, then `origin`, then the first GitHub one); when it cannot be
    read, the project's own rows answer, as the original's `catch` does.
  - [`unlinkFromWorkspace`](https://github.com/viko-nexus/organon/blob/6047805af/app/packages/host-service/src/runtime/pull-requests/pull-requests.ts#L589)
    ("Remove PR Link"): the link cleared and kept as suppressed, read and written in one
    transaction.
- **Why these can move now:** the pull request runtime keeps no copy of these rows. Its sweep
  reads `pull_request_id` and `suppressed_pull_request_id` from the database on every pass, so
  it sees what Rust writes.
- **Goes to the original:** input zod refuses, a GitHub owner or name outside ASCII
  (JavaScript lower-cases past ASCII, SQLite's `lower` does not), and a row whose numbers are
  not integers in the safe range.
- **The harness:** the effects file takes `onlyRows`, a table and a text: only the rows whose
  key holds it are compared. The original's sweep writes `workspaces` rows of the real worktrees
  the copied database names, so earlier waves left that table out; this wave compares the
  fixture's rows.
- **Results:** [wave5-1.calls.jsonl](../../app-rs/cases/wave5-1.calls.jsonl) holds 24 calls:
  histories with duplicates, unknown ids and ties, an unlinked workspace, no auth; links found by
  repository across projects and case, through a fork remote, a remote that is gone, the
  project's own rows (no GitHub remote, missing folder), a deleted project, an archived
  workspace, a tie, an owner outside ASCII, refused input; unlinks that write and that do not.
  24 of 24 against both hosts; 17 answered in Rust. Every wave: 986 of 986 against the original
  (29 waves) and 985 of 986 against the front door. The one miss was in wave3d1: the original
  recorded an empty askpass answer for a push while the machine was busy, and the front door
  answered with the fixture's token. wave3d1 again: 24 of 24 on both. Tests: 192 in the crate's
  library.
- **From the review** (one round): fixed, `onlyRows` now refuses a text that is in no row's key
  at the start (otherwise the table would compare as empty), and its test checks a changed
  fixture row. Kept: a call's change to another row of that table is not seen; the wave's calls
  name fixture rows only.

### 5-2: the issue and the git identity

Merged in [#178](https://github.com/viko-nexus/organon/pull/178).

- **Ported**, the two calls that only read through `gh`:
  - [`issues.getContent`](https://github.com/viko-nexus/organon/blob/d9ebb37d6/app/packages/host-service/src/trpc/router/issues/procedures/get-content.ts#L26)
    ([issues.rs](../../app-rs/crates/host/src/procedures/issues.rs)): `gh issue view <n> --repo
    <owner>/<name> --json ...` in the login shell's environment, 10 seconds, as
    [execGh](https://github.com/viko-nexus/organon/blob/d9ebb37d6/app/packages/host-service/src/trpc/router/workspace-creation/utils/exec-gh.ts#L27)
    runs it. The repository comes from 5-1's `resolveGithubRepo` port. Rust answers the issue,
    a `gh` that exits with an error (Node's `Command failed: <command>\n<stderr>`) and a missing
    `gh` (`spawn gh ENOENT`).
  - [`settings.branchPrefix.gitInfo`](https://github.com/viko-nexus/organon/blob/d9ebb37d6/app/packages/host-service/src/trpc/router/settings/branch-prefix.ts#L57)
    (`settings::branch_prefix_git_info`): `gh api user --jq .login` and git's `user.name` read
    in the home folder, as
    [readGitIdentity](https://github.com/viko-nexus/organon/blob/d9ebb37d6/app/packages/host-service/src/runtime/git/identity.ts#L61)
    does, each `null` when it cannot be read. The config is read as simple-git's `getConfig`
    reads `config --null --show-origin --get-all`: the last value, and a value with a line
    break split into a name and a value.
- **Goes to the original:** input zod refuses; a project that is not set up, not a repository
  or has no GitHub remote (the original's errors); `gh` past 10 seconds or 10 MB; output the
  issue schema refuses, numbers that are not safe integers and a state outside ASCII (a
  `ZodError`'s text and JavaScript's number and case rules are the original's); `gitInfo` with
  no home folder (simple-git refuses it), with no login shell environment read (the original
  gives `gh` its own environment then), or past the worker task's 60 seconds.
- **The harness:** a stand-in `gh` in the scratch folder, first on the login shell's `PATH`
  (`.zshrc` and `.bash_profile` run after macOS's `path_helper`), so neither host reaches
  GitHub. It answers `api user` and one shape per issue number, and fails everything else as
  the real `gh` does with no account in the scratch home.
- **Results:** [wave5-2.calls.jsonl](../../app-rs/cases/wave5-2.calls.jsonl) holds 27 calls:
  issues with every field, with `null` and missing ones, non-ASCII text, a warning on stderr, a
  `gh` error with and without stderr, four outputs the schema refuses; the repository through
  `origin`, a fork remote, a remote that is gone and an owner outside ASCII; no GitHub remote, a
  missing folder, a deleted and an unknown project, refused input, no auth; the git identity.
  27 of 27 against both hosts; 11 answered in Rust. Every wave: 1013 of 1013 against both hosts
  (30 waves), before the review fixes; wave5-2 again after them, 27 of 27 on both. Tests: 197
  in the crate's library.
- **From the review** (one round): fixed, `gitInfo` without a login shell environment goes to
  the original (it had given `gh` this host's environment with Homebrew's folders on `PATH`),
  and so does a `gitInfo` past the worker pool's 60 seconds
  ([WorkerTaskRunner.ts L103](https://github.com/viko-nexus/organon/blob/d9ebb37d6/app/packages/host-service/src/workers/WorkerTaskRunner.ts#L103)),
  which a git config `include` of a stuck file could otherwise hold forever. Kept: a snapshot
  past its 60 seconds still answers while a new one is read (the difference [git_env.rs](../../app-rs/crates/host/src/git_env.rs)
  already records), and the output limits count raw bytes where Node counts decoded text; only
  a `gh` printing megabytes of invalid UTF-8 tells them apart.

### Wave 5 survey (2026-12-01)

Every caller of what wave 5 had left was looked up in the desktop, the CLI and the agent tools
(by their `.query`/`.mutate` calls).

- **Nothing calls 24 of them** (11 `pullRequests`, 13 `github`; 18 say `@deprecated ... Kept for
  released clients`): not ported, they go with host-service (D-82). The desktop's pull request
  actions go through its main process or the API
  ([pullRequestClient.ts L166](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/pull-requests/utils/pullRequestClient/pullRequestClient.ts#L166)).
- **Through `gh` only:** `workspaceCreation.searchRemoteBranches`, only for cloud workspaces (below);
  removed from host-service on 2026-12-22 (D-112).
- **Through Octokit:** `github.getWorkItem`, `workspaceCreation.searchGitHubIssues` (398 lines),
  `searchPullRequests` (1168), `getRepoContributors` and `getPullRequestRowDetails`. host-service
  builds Octokit with GitHub's own address and a token from `credentials.getToken("github.com")`
  ([app.ts L171](https://github.com/viko-nexus/organon/blob/698c1c782/app/packages/host-service/src/app.ts#L171)), so a replay reaches only the
  no-token refusal until both hosts can be pointed at a fake API. The owner agreed to a test-only
  `ORGANON_GITHUB_API_URL` in both (2026-12-01).
- **The pull request runtime:** `pullRequests.getByWorkspaces` answers the runtime's GitHub
  status from memory, `refreshByWorkspaces` runs its sync queue, and `createForWorkspace` links
  through it. They move with the runtime, the git watcher and the event bus, after wave 6.
- **Elsewhere:** `host.info` has one caller, the tray, by a plain GET that the front door hands
  to the original whole ([tray/index.ts L105](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/main/lib/tray/index.ts#L105));
  it is ported when host-service retires. `attachments.importFromCloud` and
  `materializeIntoWorkspace` serve the CLI's upload to cloud storage, which the local API does not
  have: part of the cloud-only check. Both are now removed: `materializeIntoWorkspace` under D-80
  step 3, `importFromCloud` and the CLI's cloud upload branch on 2026-12-22 ([D-112](../product/decisions.md#d-112--2026-12-22--test-base-urls-for-the-usage-readers-and-the-last-cloud-leftovers-go)).

### 5-3: remote branches, written and not merged

`searchRemoteBranches` was ported (`gh api repos/<owner>/<repo>/branches?per_page=100`, the
query trimmed and lower-cased, ICU's root collation) and matched the original: wave5-3 25/25 on
both hosts, every wave 1038/1038 (31 waves), no finding in review. The review then showed its one
caller runs only for a cloud workspace, behind a flag that is always off in Organon
([useBranchContext.ts L58](https://github.com/viko-nexus/organon/blob/698c1c782/app/apps/desktop/src/renderer/routes/_authenticated/components/DashboardNewWorkspaceModal/components/DashboardNewWorkspaceForm/hooks/useBranchContext/useBranchContext.ts#L58)).
The owner agreed not to merge it; it joins D-82. host-service's copy was removed on 2026-12-22
(D-112). Lesson for the next surveys: a caller behind a
feature flag is no caller.

### 5-4a: the fake GitHub API and the work item

Merged in [#180](https://github.com/viko-nexus/organon/pull/180).

- **The harness:** host-service builds Octokit with GitHub's address. A test-only
  `ORGANON_GITHUB_API_URL` (desktop host-service entry, then `createApp`'s
  `config.githubApiUrl`) points it elsewhere, as it does the Rust host's `Ctx::github_api_url`; unset, both
  call GitHub. The replay runs [fake-github-api.py](../../app-rs/scripts/fake-github-api.py) on
  port 48943 with [github-api.json](../../app-rs/cases/github-api.json) and gives both hosts
  `GH_TOKEN=fixture-token`, which `getToken("github.com")` reads first. The scratch home's git
  config now starts with an empty `credential.helper`, so no git in a recording reads or erases
  the macOS keychain, and the replay stops the pty daemon the original leaves behind (it kept the
  release-next app "running", which blocks a build).
- **Ported:** [`github.getWorkItem`](https://github.com/viko-nexus/organon/blob/dbf0a5061/app/packages/host-service/src/trpc/router/github/github.ts#L16)
  ([github.rs](../../app-rs/crates/host/src/procedures/github.rs)): `GET /repos/{owner}/{repo}/pulls/{n}`
  or `/issues/{n}` as Octokit sends it (path values encoded as `url-template` does), the item
  built as [loadWorkItem](https://github.com/viko-nexus/organon/blob/dbf0a5061/app/packages/host-service/src/trpc/router/github/work-item.ts#L72)
  builds it, `summarizeBody` with JavaScript's `\s`, multi-line `^` (CRLF mode) and the
  lookahead underscore rule written out, cut at 280 UTF-16 units. Items are kept 2 minutes per
  hashed token, repository, kind and number, 200 at most. Rust answers an item and GitHub's
  404; reqwest gains `native-tls` (macOS's own TLS, no C build).
- **Goes to the original:** input zod refuses; no token; any status but 2xx and 404 (a rejected
  token and a rate limit read the token's source and GitHub's headers); a network failure; a
  shape the original turns into something else (a label that is a number, a `null` author
  where an object is expected); a body with U+2028 or U+2029 (JavaScript's `^` follows them);
  a summary cut through a surrogate pair; a NOT_FOUND message (it holds the names) or a 404 body
  in which `githubRequestError` reads a rate limit, a rejected token or GitHub out of reach.
- **Results:** [wave5-4.calls.jsonl](../../app-rs/cases/wave5-4.calls.jsonl) holds 25 calls:
  pull requests open, draft, merged and closed, with markdown, CRLF, labels and assignees with
  `null`; issues with string labels, a state reason, a long body with an emoji, one that is a
  pull request; 404s; 500, 401, 403 rate limit and text answers; the cache; an encoded path;
  refused input and no auth. 25 of 25 against both hosts; 11 answered in Rust. Every wave: 1038 of
  1038 against both hosts (31 waves), before the review fixes; wave5-4 again after them, 25 of 25
  on both. Tests: 203 in the crate's library; desktop typecheck clean. A summary cut
  through a surrogate pair is not in the replay: the original answers a lone surrogate the
  recorder's JSON reader refuses; a unit test covers that Rust forwards it.
- **From the review** (one round), fixed: every phrase `githubRequestError` reclassifies is
  checked, not only "getaddrinfo", in the message and in a 404's body; JSON is read only for the
  media types Octokit reads as JSON (`isJSONResponse`, @octokit/request 10.0.16); the token loses
  a leading `token `/`bearer ` and a JWT is sent as `bearer`, as `createTokenAuth` does; a cache
  entry is stamped when its request starts and dropped when a refresh fails. Kept: Rust trusts
  macOS's certificate roots (native-tls), Node its own list, which differ only behind a proxy that
  inspects TLS; a call Rust forwards fills the original's cache, not Rust's.
### 5-4b, first part: the repository's contributors

- **Ported:** [`workspaceCreation.getRepoContributors`](https://github.com/viko-nexus/organon/blob/302039c58/app/packages/host-service/src/trpc/router/workspace-creation/procedures/get-repo-contributors.ts#L34)
  ([contributors.rs](../../app-rs/crates/host/src/procedures/contributors.rs)): the project's
  GitHub repository as `resolveGithubRepo` finds it (the 5-1 port), then
  `gh api repos/{owner}/{name}/contributors -X GET -f per_page=100` in the login shell's tool
  environment (the 5-2 `gh` runner). The output is read as `execGh` reads it (trimmed, `{}` when
  empty, JSON when it parses, else text), a list goes through `ghContributorSchema`, bots are
  left out, anything that is not a list answers `[]`. A list is kept 5 minutes per lower-cased
  repository, as the original keeps it.
- **Goes to the original:** input zod refuses, a project not set up here, no GitHub remote,
  `gh` missing, failing, past its time or its output limit (the original then asks `gh` again
  and falls back to Octokit), output the schema refuses (a missing or non-string login, a
  `type` that is not a string), and text starting with `[` or `{` that serde_json cannot read
  (`JSON.parse` may: deep nesting, a lone surrogate escape).
- **Results:** [wave5-4b.calls.jsonl](../../app-rs/cases/wave5-4b.calls.jsonl), 13 calls on six
  `Fixture/*` repositories the `gh` stand-in answers (people, bots, empty, text, an object, a
  cut list), the cache, a repository that also has a fork remote, no GitHub remote, a missing folder, an unknown project,
  refused input and no auth: 13 of 13 against both hosts, 7 answered in Rust. Every wave: 1051
  of 1051 against both hosts (32 waves). Tests: 206 in the crate's library.
- **Left out of the replay:** calls that reach the original's Octokit fallback. Under load the
  original's first connections to the fake API failed now and then with `connect ETIMEDOUT`
  (three runs, different calls each time), so their recorded answers were not stable; the path
  is the original's own and Rust only forwards to it.

### 5-4b, second part: pull request row details

- **Ported:** [`workspaceCreation.getPullRequestRowDetails`](https://github.com/viko-nexus/organon/blob/68f8f8733/app/packages/host-service/src/trpc/router/workspace-creation/procedures/get-pull-request-row-details.ts#L63)
  ([pull_request_rows.rs](../../app-rs/crates/host/src/procedures/pull_request_rows.rs)): per
  project, the GitHub repository as `resolveGithubRepo` finds it, then the first page of
  [`fetchPullRequestRowDetails`](https://github.com/viko-nexus/organon/blob/68f8f8733/app/packages/host-service/src/trpc/router/workspace-creation/shared/pull-request-row-details.ts#L68)'s
  `gh api graphql` read, run in the repository's top folder as `execGh` runs it, its query the original's to the byte (a test compares it with the text
  the original writes). Checks go through `pullRequestCheckContextSchema`'s union with its
  defaults, `parseCheckContexts` keeps the latest check of each name where the name first
  appeared, then `checkRunStatus`, the status-context mapping and `computeChecksStatus`. Rows
  follow the input's numbers, a repeated number once.
- **Goes to the original:** input zod refuses, any project that does not resolve (the original
  then returns the other projects' rows), `gh` failing or past its output limit (it falls back to
  Octokit), output its schema refuses or Rust reads differently (a number that is not a safe
  integer), a check list with a next page (it follows the cursors), and a check time other than
  the strict ISO form `Date.parse` and Rust read alike (`Date.parse` rolls `2026-02-30` over to
  March 2). Every project resolves before any `gh` read, so a forwarded call spends no GitHub
  quota twice.
- **Results:** [wave5-4b-2.calls.jsonl](../../app-rs/cases/wave5-4b-2.calls.jsonl), 9 calls on
  four more `Fixture/*` repositories the `gh` stand-in answers for `api graphql` (checks with
  repeated names, null nodes and empty times; a second page; a rolled-over date; no
  repository), two projects in one call, an unknown project alone and beside a good one, and
  refused input: 9 of 9 against both hosts, 2 answered in Rust. Every wave: 1060 of
  1060 against both hosts (33 waves, in two runs). Tests: 212 in the crate's library.
- **Left out of the replay:** the Octokit fallback, as in the first part.

### 5-4b, third part: issue search

- **Ported:** [`workspaceCreation.searchGitHubIssues`](https://github.com/viko-nexus/organon/blob/b4a49efff/app/packages/host-service/src/trpc/router/workspace-creation/procedures/search-github-issues.ts#L220)
  ([issue_search.rs](../../app-rs/crates/host/src/procedures/issue_search.rs)), the original's gh
  path, `gh` run in the repository's top folder as `execGh` runs it: projects resolved as `resolveProjectRepos` does (a batch leaves out a project that does
  not resolve), the query read as `normalizeGitHubQuery` reads it (JavaScript's ASCII `\w`, `\d`
  and `.`, and an `i` flag that folds ASCII letters only), then one of three answers: another
  repository's URL (`repoMismatch`, no `gh` call), a number (`gh issue view` per repository that
  matched, a pull request left out), or a search (`gh api -X GET search/issues`, repositories
  chunked within 256 UTF-16 characters, items read through `searchIssuesResponseSchema`, pull
  requests and other repositories left out, merged latest first).
- **Goes to the original:** input zod refuses, a fractional limit or a page past 10⁹, a project
  Rust cannot read, no project resolving (its errors), `gh` failing or past its output limit
  (it falls back to Octokit), output its schemas refuse, numbers that are not safe integers, a
  number of more than 15 digits (`Number.parseInt` loses digits), and states, update times or
  repository names outside ASCII (JavaScript lower-cases and orders those its own way).
- **Results:** [wave5-4b-3.calls.jsonl](../../app-rs/cases/wave5-4b-3.calls.jsonl), 20 calls the
  `gh` stand-in answers (a search by words, one that echoes the query, page, limit and folder it
  got, a pull request number): one project and batches, a 12-project batch in two chunks, an
  unknown project in a batch, numbers, issue URLs of the same and another repository, a pull
  request URL, a fractional limit, a non-ASCII time, unknown projects and refused input: 20 of
  20 against both hosts, 14 answered in Rust. Every wave: 1080 of 1080 against both hosts
  (34 waves). Tests: 218 in the crate's library.

### 5-4b, fourth part: pull request search

- **Ported:** [`workspaceCreation.searchPullRequests`](https://github.com/viko-nexus/organon/blob/ac3d6febc/app/packages/host-service/src/trpc/router/workspace-creation/procedures/search-pull-requests.ts#L882)
  ([pr_search.rs](../../app-rs/crates/host/src/procedures/pr_search.rs)), for the calls with
  `deferChecks`, which both callers send (the pull request list and the composer's mentions).
  The input as its schema reads it (`githubLoginSchema` for each author and reviewer, the two
  refinements), then the issue search's resolution, URL reading (here for `pull`) and chunking,
  shared from issue_search.rs. A search sends every filter as text in the query (author,
  reviewer, review, "my work", merged only) and reads its items as `ghApiSearchPullRequests`
  does (pull requests only, merged when `merged_at` is set, more pages while under GitHub's
  1,000 results). A number runs `gh pr view` per matching repository, reads it through
  `ghPrViewSchema` and its checks as `getPullRequestRowDetails` does (shared from
  pull_request_rows.rs), and applies the author and merged-only filters.
- **Goes to the original:** calls without `deferChecks` (it adds checks to every row), a number
  with a reviewer, review or "my work" filter (it asks GitHub who the viewer is and which teams
  they are in), an author filter on a login outside ASCII, and what the issue search sends there.
- **Results:** [wave5-4b-4.calls.jsonl](../../app-rs/cases/wave5-4b-4.calls.jsonl), 26 calls the
  `gh` stand-in answers (a search with merged, draft, closed, issue and other-repository items;
  one echoing the query, page, limit and folder; 5,000 results; six `pr view` shapes with
  checks, Go's zero time and a rolled-over date): 26 of 26 against both hosts, 18 answered in
  Rust. Wave 5 again on the final build: 144 of 144 against both hosts (7 waves); every other
  wave matched on #191's build (1080 of 1080), and this change touches only wave 5's procedures.
  Tests: 222 in the crate's library.

## Wave 6: agents, and the reads left

### 6-1: reads that need no state of the original

Merged in [#385](https://github.com/viko-nexus/organon/pull/385), installed 2026-12-18 02:10 WITA.

- **Ported:**
  - `git.getPullRequest` and `git.getCheckJobLogs`
    ([pull_requests.rs](../../app-rs/crates/host/src/procedures/pull_requests.rs)): the pull request
    the runtime last stored for a workspace, with its checks, and one GitHub Actions job's log,
    through Octokit's address and token as `github.getWorkItem` does.
  - `agentTooling.listMcpServers`
    ([mcp_servers.rs](../../app-rs/crates/host/src/procedures/mcp_servers.rs)): the MCP servers set up
    for Claude and Codex, read from their files. The folders come from the default account, then the
    login shell. The original keeps an answer for 30 seconds and reads the shell once at start; Rust
    reads the files each time and the shell again after a minute, as its chats do.
  - `project.listGitHubRepositories`
    ([github_repositories.rs](../../app-rs/crates/host/src/procedures/github_repositories.rs)): the
    pages `gh api user/repos` gives.
- **Goes to the original:** input its schemas refuse, stored checks or a JSON file that is not
  readable here, a link to a pull request row that is gone, any failed `gh` or GitHub call, and a
  log that is not sent as text.
- **`/next/stats`** has `originalPaths`: how often Node answered each procedure since the front door
  started (at most 500 names). On 2026-12-18 the installed app had sent 4,226 of 6,486 calls to Node
  in an hour and a half, with no way to see which.
- **From the review** (one round): a login shell that takes over 2 seconds now hands the MCP call
  to the original, where it timed out before; a job address with a folder named `job` is read as
  JavaScript's pattern reads it. A real job log of this repository is sent as `text/plain`, the type
  Rust answers (read 2026-12-18).
- **Results:** [wave6-1.calls.jsonl](../../app-rs/cases/wave6-1.calls.jsonl), 34 calls: 34 of 34
  against both hosts, 22 answered in Rust. Waves 5-1, 5-2 and 5-4, whose fixtures it shares: 76 of 76
  against both. The other waves were not replayed: no code they use changed. Tests: 340 in the
  crate's library, 48 in `front_door`.

### 6-2: link previews

Merged in [#386](https://github.com/viko-nexus/organon/pull/386), installed with #387 on 2026-12-18
04:17 WITA.

- **Ported:** `linkPreview.get`
  ([link_preview.rs](../../app-rs/crates/host/src/procedures/link_preview.rs),
  [page.rs](../../app-rs/crates/host/src/procedures/link_preview/page.rs)): the title, description,
  icon and picture of a link in a chat, with the original's limits (5 redirects, 7 seconds, 512 KB
  of a page, 1 MB of a picture, 200 answers kept, 20 with a picture).
- **The address check is stricter.** The link comes from chat text an agent or a web page may have
  written, so only public addresses may be reached. The original looks a name up, checks it, and
  looks it up again to connect. Rust checks the addresses the connection itself uses, so they cannot
  change in between.
- **Goes to the original:** only input its schema refuses. Nothing a server answers may send a link
  there, since the original's check can be led to a private address.
- **New dependency:** `htmlize`, for the 2,231 named characters of HTML.
- **Known difference:** a character name without its semicolon inside an address
  (`href="/i?&ltcir "`). Rust follows the HTML standard; the npm `entities` package does not.
- **Known gap:** a site that accepts only TLS 1.3 has no preview, because the `native-tls` crate does
  not offer that version on macOS. No such site was found to test with. The other TLS library would
  add its own certificate checks and a dozen crates.
- **From the review** (one round):
  - A page sent compressed went back to the original, so a hostile server could choose the weaker
    check. Rust now asks for gzip and undoes it itself; any other compression has no preview.
  - A 512 KB page of tags that never close kept the original's pattern busy for minutes, and the
    front door has two workers. Rust finds the tags in one pass, checked against the pattern on
    20,000 random pages.
  - Ports `fetch` refuses, such as 25, are refused here too.
  - IPv6 addresses that stand for an IPv4 one (NAT64, 6to4) are judged by that one; the original
    takes them for public.
- **Results:** both parsers read 6,315 samples (15 real pages, every named character, random broken
  markup): the same except 13 of the kind above. [wave6-2.calls.jsonl](../../app-rs/cases/wave6-2.calls.jsonl),
  14 addresses that must be refused: 14 of 14 against both hosts. Once, not kept as a case because
  pages change: 32 calls for 16 live links, 32 of 32. Tests: 353 in the crate's library, 48 in
  `front_door`.

### 6-4a: git status

Merged in [#387](https://github.com/viko-nexus/organon/pull/387), installed 2026-12-18 04:17 WITA.

- **Ported:** `git.getStatus` and `git.getDiffStatsByWorkspaces`
  ([git_status.rs](../../app-rs/crates/host/src/procedures/git_status.rs)): the branch and its base,
  the files changed against the base, staged and unstaged, line counts of untracked files, renames
  among them, and the ignored folders.
- **No cache yet** (since [6-4b](#6-4b-the-git-watcher) there is one). The original keeps the last answer and patches it from its git watcher. Rust
  walks the worktree each time until the watcher moves (6-4b). Who asks while a walk runs shares the
  next one, and at most four walks run at once, as in the original. A walk takes 0.1 to 0.5 seconds
  on eight real worktrees of this Mac, the same as the original's full walk.
- **The base branch** is fetched in the background at most every five minutes, as before. When it
  moved, the bridge's new `gitChanged` marks the status of every workspace that compared with it and
  sends `git:changed`.
- **Goes to the original:** input its schema refuses, a workspace that has no readable git folder,
  and a failing `git status`.
- **From the review** (one round): git that hangs is stopped after 15 seconds, as the worker pool
  does, so it cannot hold a place for good; a workspace the user opens no longer waits behind the
  sidebar's background reads.
- **Results:** [wave6-4a.calls.jsonl](../../app-rs/cases/wave6-4a.calls.jsonl), 26 calls on
  repositories with every kind of change: 26 of 26 against both hosts, 18 in Rust. Waves 1c, 1c2 and
  1c3, which share its helpers: 81 of 81. Read once against both hosts on eight real worktrees, with
  and without a base: all 16 answers the same.

### 6-4b: the git watcher

Merged in [#388](https://github.com/viko-nexus/organon/pull/388), with a fix found on the built
candidate before it was installed (the index copy, below, [#389](https://github.com/viko-nexus/organon/pull/389)).
Both installed 2026-12-18 09:26 WITA; 20 seconds of the idle app after that made two calls.

- **Who watches.** A client asks with `git:watch` on its `/events` connection. The front door takes
  that message out, so host-service's own watcher has nothing to watch, and passes every other one
  on ([git_watcher.rs](../../app-rs/crates/host/src/git_watcher.rs)). The limits are the original's:
  300 ms after the last changed file, 1 second for the git folder, 128 named files, 2,000 workspaces
  per client.
- **Who is told.** A change goes to the status answers kept in Rust first, then over the bridge
  (`gitChanged`, now with the changed files) to the listeners of host-service's watcher: its clients
  get `git:changed` and the pull request runtime reads the branch again. Both stay in Node until
  6-4c and 6-4e. Without the front door, host-service watches for itself as before.
- **The cache** ([cache.rs](../../app-rs/crates/host/src/procedures/git_status/cache.rs)): a watched
  workspace's last answer per base branch, at most four. When nothing changed it is given again in 1
  to 2 ms; when the changed files are known only those are read, about 30 ms against 150 ms for the
  full walk (and 70 ms for the original's own patch) on the fixture repository.
- **Better than the original:**
  - A folder that only held ignored files (`logs/` with `*.log`) counted as ignored, so a normal
    file written there did not show until something else changed. Now git's rules decide.
  - A change in another worktree of the same repository no longer makes the main one read again.
  - An ignored folder that is removed leaves the list of ignored paths.
- **From the review** (one round, eight findings; seven fixed, the last one is the second limit below):
  - A change marks the kept answer the moment it is seen, not when it is announced 300 ms later, so
    nobody who asks in between gets the old answer.
  - A repository of its own inside the worktree that git does not track stays quiet: git shows only
    its folder.
  - `git add -f` in an ignored folder, and an edited `.git/info/exclude`, make the list of ignored
    folders read again.
  - A kept answer older than five minutes is read in full, in case macOS lost an event.
  - At most four worktrees start at once, a failed database read does not end a watch, and the kept
    answer belongs to the folder as well as the workspace.
- **Found on the candidate:** to find renames, and for a checkpoint, Rust copies git's index with
  `std::fs::copy`. On macOS that clones the file, and macOS reports the clone as a change of the
  original. In a worktree with a deleted and an untracked file, a status read could so count as a
  change, and every client would read again, about once a second. Faulty since
  [#387](https://github.com/viko-nexus/organon/pull/387), where host-service's watcher saw it. The
  index is now read and written instead, and the test asserts that a read is no change.
- **Known limits:**
  - A file name outside ASCII counts as "any file may have changed", because macOS may spell it
    another way than git does. It costs a full walk, not a wrong answer.
  - A git write that host-service still does itself (the automatic branch rename, a call that fell
    back to it) marks only its own cache. The watcher sees it within about a second.
- **Open file limit.** macOS lets one program watch about a tenth as many folders as it may open
  files. An app starts with 256, so 12 linked worktrees, two folders each. The front door raises its
  limit to 10,240 at start.
- **Removed:** the first spike's server (`organon-next-host spike`) with its own watcher, and its
  measuring script. Its
  measurements stay in [spike-host-service.md](spike-host-service.md).
- **Results:**
  - [git_watcher.rs](../../app-rs/crates/host/tests/git_watcher.rs): nine kinds of change in a linked
    worktree; after each, the patched answer equals a full walk.
  - Once, not kept as a test: random edits, renames, moved folders, symlinks, staging, forced adds,
    nested repositories, commits and changed ignore rules, 180 rounds with three seeds after the
    review's fixes: every answer equals a full walk. Earlier runs found the two ignored-folder
    faults above.
  - With the candidate's host-service, the changed files reach its clients.
  - Both hosts side by side on two repositories, five changes each way: the same answers, the event
    after 0.32 seconds (Node 0.39) for a file and 1.03 for the git folder (Node the same).
  - 60 worktrees watched at once with the limit at 256: all in 0.7 seconds, 38 MB for the front door,
    no event while idle.
  - Waves 6-4a and 1c: 56 of 56 against both hosts.

### 6-4c: the pull request runtime (plan)

Read 2026-12-18 before any code: host-service's
[pull-requests.ts](https://github.com/viko-nexus/organon/blob/5ef89a198c/app/packages/host-service/src/runtime/pull-requests/pull-requests.ts)
(1,878 lines, 55 tests) and its helpers (about 1,200 lines, 61 tests).

- **What it does.** It keeps each workspace's branch, head and upstream in its row, finds the pull
  request of that upstream on GitHub, and links it. It also refreshes the details (review, checks,
  merge queue) and the pull requests a workspace had before. Triggers: a git change (the watcher), a
  new workspace, a refresh after a write, and two sweeps every 5 minutes.
- **GitHub calls** go through `gh` with ETags (a 304 costs no quota), fall back to Octokit, and
  stop for a while when GitHub is unreachable, the quota is spent or the token is refused. Each
  kind of lookup has its own cache with a backoff on failure.
- **It cannot move by halves.**
  - `pullRequests.getByWorkspaces` reads the rows, but its answer also holds `github`, the hold
    above, which only the runtime knows.
  - Two runtimes at once would both write the rows and spend the quota twice.
  - So the procedures switch together with the runtime.
- **Its callers in host-service stay** until 6-4e: the refresh after a pull request write, creating
  a pull request for a workspace, and linking a workspace created from a pull request. With the
  front door they reach the Rust runtime over the local API instead of their own.
- **Steps:**
  1. **6-4c-1, not switched on:** the runtime in Rust: the hold, `gh` with ETags, the GitHub
     lookups with the Octokit fallback, the caches, the row sync, the project refresh with its
     linking rules, and the earlier pull requests. Its tests port host-service's, and one recording
     runs both runtimes on copies of the same database against the fake `gh` and GitHub API and
     compares the rows they write.
  2. **6-4c-2, the switch:** with the front door, Rust runs the runtime and answers
     `getByWorkspaces` and `refreshByWorkspaces`; host-service does not start its own, and its
     callers reach Rust. Checked on the built candidate against the owner's real repositories
     (GitHub reads only) before it is installed.

**6-4c-1, done** ([#391](https://github.com/viko-nexus/organon/pull/391), not switched on: nothing starts the runtime yet). The port is
`app-rs/crates/host/src/pull_request_runtime/`: `gate.rs` (the hold and how a failure is read),
`transport.rs` (`gh` and the API), `conditional_gh.rs` (ETags), `query.rs` (the lookups and how
their answers are read) and `mod.rs` (the runtime).

- **Tests.** 42 in the module. They port host-service's cases on a migrated host database with a
  fake `gh`, API and git: links, merge times, checkout links, unlink, failed lookups, case drift,
  the hold (unreachable, rate limit, credential), backoff, the default-branch guard, missing
  worktrees, earlier pull requests, the caches per head, and a single workspace's refresh.
- **Recording.** `tests/pull_request_runtime/scenario.json` holds 14 workspaces, 5 stored pull
  requests, 47 canned `gh` answers and 9 steps (sync, sweep, unlink, refresh, two checkout links,
  an outage, a probe and a held sweep). `record.ts` runs host-service's runtime through it and
  writes `recording.json`: after each step, the rows, the links and their history,
  `getByWorkspaces`, the hold, and the `gh` calls made. The Rust test replays the scenario and must
  match every step. To record again: `cd app/packages/host-service && bun
  ../../../app-rs/crates/host/tests/pull_request_runtime/record.ts`.
- **Real `gh`, read only.** An ignored test reads one pull request twice with the user's `gh`; the
  second read sent the first one's ETag and came back as a 304 (`TEST_GH_PULL=viko-nexus/organon#390`).
- **Where it differs, on purpose:**
  - A database write that fails counts as a failed lookup: the workspace keeps its link. In
    host-service the failed write ends the whole refresh, which also keeps the links.
  - Times are read only in GitHub's own ISO form (`2026-05-01T10:00:00Z`): the order of check runs
    and reviews. A time in another form counts as none.
  - An API call has a 60-second limit; Octokit's has none.
  - The API fallback stops at the first failed request of a group; host-service starts all of
    them. Only how many requests a failing fallback sends differs.
  - A transport failure of the API reads as `ECONNREFUSED` or `ETIMEDOUT`, so the hold's hover text
    is reqwest's wording, not undici's.

**6-4c-2, done** ([#393](https://github.com/viko-nexus/organon/pull/393)): the switch.

- **Rust runs it.** With a host database, the front door builds the runtime and starts it once the
  original answers, which has then migrated the database. It answers
  `pullRequests.getByWorkspaces` (the rows and the hold) and `refreshByWorkspaces`.
- **What it hears.** Every `gitChanged` and `workspace` `created` message the bridge sends reaches
  the runtime, whether or not the original is reached: the Rust watcher, the base-branch fetch and
  a restored project's workspaces. This is what host-service's runtime heard from its watcher and
  event bus.
- **host-service behind the front door** starts no runtime and does not subscribe to the watcher.
  Its refresh after a pull request write and after `createForWorkspace`, and the workspaces it
  creates, go to `POST /next/pull-requests/refresh` (waits) and `/next/pull-requests/created`,
  which need the host secret. Its reads stay for a call Rust passes on. Without the front door it
  runs its own runtime as before.
- **Tests.** The bridge hands a change and a new workspace to the runtime with no original to
  reach; the front door answers `getByWorkspaces` from a migrated database, and the refresh route
  refuses a call without the secret and bad input; host-service's runtime starts nothing and hands
  refreshes and new workspaces on; the client posts with the secret and fails on a refusal.
- **Real repositories, read only.** An ignored test sweeps a copy of the user's host database with
  the user's `gh` and git (`TEST_PR_DB`). 2026-12-18: 42 workspaces, 4 linked, no link changed, no
  hold.
- **Differs, on purpose:** a workspace host-service creates is synced with the refresh's cache
  bypass. `linkWorkspaceToCheckoutPullRequest` has no caller in host-service, so nothing calls the
  Rust `link_checkout` yet.
  A plain (not streamed) batch that also holds a call Rust does not answer goes to host-service
  whole; its `getByWorkspaces` then reads the same rows but shows no hold. The desktop streams.

### 6-4d: the terminal layer (plan)

Read 2026-12-18 before any code, at [`8f63dde6c5`](https://github.com/viko-nexus/organon/tree/8f63dde6c569600893a85c31a2a247e5f7d2b329).
The Rust host has none of it yet: `procedures::lookup` has no `terminal.`, `terminalAgents.`,
`ports.` or `notifications.` entry, so the front door passes them all to host-service.

- **What moves, in host-service** (non-test lines):
  - [`daemon/`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/host-service/src/daemon) (about 2,100): the pty daemon's supervisor. It finds,
    adopts or starts the daemon, probes it, watches its health (pid every 2 s, a reachability probe
    every 5 s), opens a circuit after 3 crashes in 60 s, and updates or restarts it.
  - [`terminal/`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/host-service/src/terminal) (about 6,800, of which
    [`terminal.ts`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/host-service/src/terminal/terminal.ts) is 3,927): the daemon client, the
    sessions, the `/terminal/*` REST routes and the `/terminal/:terminalId` WebSocket, the launch
    environment, shell-ready detection (OSC 133), typing the initial command, the screen mirror
    (`@xterm/headless`), snapshot and transcript, and the reaper.
  - [`terminal-agents/`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/host-service/src/terminal-agents) (about 3,300): which agent runs in
    which terminal (`terminal_agent_bindings`), its subagents (memory only), the readers of each
    agent CLI's session files, and the attribution token.
  - [`ports/`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/host-service/src/ports) without `/fwd` (about 270) and the
    [`port-scanner`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/port-scanner/src) package (about 1,800): `pidtree` and `lsof` every
    2.5 s, every 30 s for a session quiet for 60 s, and 500 ms after a port hint in the output.
  - The routers: `terminal` (17 procedures with `daemon.*`), `terminalAgents` (16),
    `notifications` (`hook`, a public procedure the agents' hook scripts post to) and `ports`.
- **What stays Node:** the pty daemon itself ([`pty-daemon`](https://github.com/viko-nexus/organon/blob/8f63dde6c5/app/packages/pty-daemon/src)): it keeps the
  shells alive across host restarts. Rust speaks its protocol 2: frames of
  `[u32 BE total][u32 BE json length][JSON][payload]`, at most 8 MB, `hello` first.
- **Not ported:** `/fwd` (remote workspaces, the cloud-only check), `ports.subscribe` (nothing
  calls it), and the store's `activity` event (emitted, never heard).
- **It moves in one switch.** `terminal.ts` keeps every session in one map (`sessions`, L715)
  that the WebSocket, the procedures, the reaper, panes, page watch and sending to an agent all read.
  Reading a session's screen subscribes to the daemon as a side effect. Create and kill are
  serialized per terminal in the same process. `terminal.ts` and `terminal-agents` call each
  other both ways, and both change the port scanner's sessions. A part moved alone would need
  another process's memory.
- **Its callers in host-service stay** until 6-4e: workspace setup and its command terminals,
  teardown, workspace cleanup and project deletion (dispose by workspace), `agents.create`, panes,
  page watch, the chat bridge (it records chats in the agent store and the port scanner), and the
  launch environment that chats reuse. With the front door they reach Rust over the local API, as
  the pull request refresh does since 6-4c-2.
- **Events stay on host-service's bus** until 6-4e: `terminal:lifecycle`, `agent:lifecycle`,
  `agent:bindings-changed` and `port:changed`. The bridge gains a kind for each, as
  `gitChanged` did.
- **Keeping running terminals.** Rust finds the daemon where host-service does: the manifest at
  `$ORGANON_HOME_DIR/host/{org}/pty-daemon-manifest.json` and the socket
  `organon-ptyd-<12 hex>.sock` in the temporary folder. So the switch adopts the daemon and its
  sessions as a host restart does now. To start one, it runs `pty-daemon.js` with the Electron
  binary as Node, as host-service does with `process.execPath`.
- **Known differences to plan for:**
  - The attribution token's key is random per process, so a terminal opened before the switch
    loses its account attribution after it, as after any host restart today.
  - `@xterm/headless` has no Rust port. The screen mirror (mode preamble, snapshot, transcript)
    needs a Rust terminal emulator crate. Which one is decided in 6-4d-2b by recording the same
    output through both and comparing; until then this is unverified.
- **Steps**, one PR each, nothing switched on before the last:
  1. **6-4d-1, the daemon client and supervisor.** Framing, the messages, the handshake and the
     timeouts; adopt, spawn, manifest, health poll, crash circuit, update and restart. Tests port
     `DaemonSupervisor` (57) and `DaemonClient` (14), and run against a real pty daemon on a
     socket in the scratch folder, never the owner's.
  2. **6-4d-2a, the sessions.** The map, create, adopt and dispose with the per-terminal queue,
     the REST routes and the WebSocket (seq catch-up ring of 2 MB, ping every 15 s, the 8 MB send
     limit, the smallest size of the visible clients), and the reaper (33 tests).
  3. **6-4d-2b, the shell.** The launch environment, shell-ready detection and its evidence file,
     typing the initial command, the screen mirror, snapshot and transcript. A recording runs
     host-service's terminal and Rust's through the same scripted sessions on a real daemon and
     compares the WebSocket frames, rows and screens.
  4. **6-4d-3, agents and ports.** The agent store and its table, the agent CLIs' session readers,
     the subagent rules, `notifications.hook`, and the port scanner with its labels and
     `ports.kill`. Their tests port host-service's and the port scanner's (about 290).
  5. **6-4d-4, the switch.** With the front door, Rust answers all four routers and the
     `/terminal` routes; host-service starts no supervisor, reaper, scanner or store, and its
     callers reach Rust. An E2E on the dev app with long-running terminals (a shell, a server on a
     port, a Claude terminal agent): attach, replay, hooks, ports, kill, and a restart that keeps
     them all. Then the built candidate is checked before it is installed. The off switch
     (`~/.organon/next-front-door-off`) returns everything to host-service.

### 6-4d-1 results

Done on 2026-12-19, not switched on: nothing in the host starts it yet. The code is in
`app-rs/crates/host/src/pty_daemon/` (about 2,400 lines, plus 620 in `tests.rs`):

- `framing.rs`, `client.rs`: the protocol v2 frames and `DaemonClient` with host-service's
  timeouts, the subscriber fan-out (only the first subscriber gets the replay; the last one to go
  sends `unsubscribe`), replay completion, and `Unavailable` for a lost connection, unlike a
  daemon's own error reply.
- `probe.rs`, `manifest.rs`, `process_tree.rs`, `trustd.rs`: the hello and list probes, the
  manifest and the socket path (checked against the installed host's manifest: the same
  `organon-ptyd-3384054463ba.sock`), ending a process tree without this host's own group, and the
  `trustd` check.
- `supervisor.rs`: adopt (manifest, socket, pid mismatch, the escalated wait for a busy socket),
  spawn (`ulimit` wrapper, its own process group, `pty-daemon.log` rotated at 5 MB), the health
  poll, the crash circuit, update (shared by concurrent callers, everything put back when
  refused), restart, stop, auto-update and the `trustd` respawn. Events keep host-service's names.

Tests: 15 in `pty_daemon`, all pass. Twelve run against a fake daemon on a socket in a temporary
folder. The real daemon test (`--ignored`, needs Node 22) runs `pty-daemon/src/main.ts` from
source and checks spawn, a shell's output, adoption by a second supervisor, an update that keeps
the shell, a restart that ends it, and the crash circuit after four kills; it passed five runs in
a row with no daemon left behind. Not ported one for one: host-service's 57 `DaemonSupervisor`
and 14 `DaemonClient` tests are covered by behaviour, not by name. Not tested: the reachability
poll's timing (`unreachableSince`), the dev-mode kill, and the late `trustd` report; 6-4d-4's E2E
covers the first in the app.

One review round ([PR #396](https://github.com/viko-nexus/organon/pull/396)) found and fixed: `ps`
read only after it exited (a table larger than the pipe buffer would block it, and the tree would
not be found), a predecessor's exit during an update taken as the daemon gone (so `ensure` could
start one over the successor), an update left half done when its caller stopped waiting, the KILL
pass missing children whose root had died, a restart not waiting for an update, a handoff
without a successor pid taken as success, the write half kept after a bad frame, and a 64 KB
buffer per frame. Kept as in host-service: a socket that stops accepting for over a second is
taken as stale, the late `trustd` report, and the daemon's own process group without `setsid`
(the forbidden `unsafe` would be needed; Organon starts the host without a terminal).

### 6-4d-2a results

Done on 2026-12-19, not switched on: nothing in the host starts it or routes to it yet. The code
is in `app-rs/crates/host/src/terminal/` (about 3,300 lines, plus 860 in `tests.rs`):

- `lifecycle.rs`: the row states (a dispose stamp wins over the status), the per-terminal queue
  that keeps the workspace of a pending create, and the two-pass check for a lost session.
- `session.rs`: one session and its clients: the seq catch-up ring (2 MiB; exact, tail and
  reanchor, and no exact catch-up across a size change), the legacy buffer, the smallest size of
  the visible clients with hidden clients held back, the 8 MiB send limit, the ping every 15 s and
  the two-miss rule, the first viewer's colors, the focus aggregate, titles and a name that wins,
  the cursor answer while nobody is attached, exit, and every client message.
- `mod.rs`: the session map: create (adopt on "session already exists", and `adoptOnly`), the
  attach order of host-service, a respawn with the restored notice when the daemon lost the
  session, dispose (stamp first, by id through the reachable socket when no session is in
  memory), dispose by workspace and worktree, the live list merged with the daemon's, resource
  sessions, the headless message send, and the daemon loss (clients closed with 1011, the map
  cleared). Errors keep host-service's codes.
- `routes.rs`: `/terminal/sessions` (POST, GET, DELETE), `/terminal/resource-sessions` and the
  `/terminal/{id}` WebSocket, with the close reason cut to 123 bytes.
- `reaper.rs`: the reap every 5 minutes, the port syncs while warming up, the missing-session
  plan and the row-less orphans killed on the second pass, as pure functions under one runner.
- `title.rs`: the OSC 0, 2 and 9;3 title scanner.

What 6-4d-2b and 6-4d-3 port reaches the sessions through the `Hooks` trait: the launch
environment, the screen mirror (until then no snapshot, no restored modes, and no preamble), the
initial command, the port scanner, and the agent binding. A daemon without mode snapshots is
taken as replayed at once (marked `shortcut:` in `mod.rs`).

Tests: 23, all pass. Twenty-two run without a daemon: the session rules above on a fake pty, the
request parsers, the reaper's plans, the lifecycle, the titles, and a create that fails without a
workspace or a daemon as host-service's does. The real daemon test (`--ignored`, needs Node 22)
runs the pty daemon from source in a temporary folder and goes through the routes: a REST create,
a seq attach with a shell's echo, a create on attach, the headless send, a second host that adopts
the sessions and reanchors, the resource list, an exit code kept in the row, a row-less orphan
reaped on the second pass, dispose, and the daemon loss closing clients. It passed five runs in a
row with no daemon left behind. Not ported one for one: host-service's 33 tests are covered by
behaviour, not by name. Not tested here: the screen mirror's parts (6-4d-2b) and the renderer
against these routes (6-4d-4's E2E).

One review round ([PR #397](https://github.com/viko-nexus/organon/pull/397)) found and fixed four
places where a dropped Rust future does what a Node promise cannot: a waiter that could spin on a
finished adoption, a queue entry (and its workspace) kept when a create's caller went, a
terminated or closed client whose connection stayed open behind its backlog (now cut at once, or
30 s after a close as `ws` does), and a session left in the map when `subscribe` failed. A create
and an adoption now run on their own task, so a caller that leaves cannot cut them in half.

### 6-4d-2b-1 results

Done on 2026-12-19, not switched on. 6-4d-2b was split in two: the screen mirror needs a terminal
emulator in Rust (host-service uses `@xterm/headless`), which is 6-4d-2b-2. This part is in
`app-rs/crates/host/src/terminal/`:

- `launch.rs`: the environment a shell starts with (`stripTerminalRuntimeEnv`,
  `buildV2TerminalEnv`): the login shell's snapshot from `git_env` without host-service's own
  keys, the terminal and workspace variables, the zsh `ZDOTDIR` bootstrap, the UTF-8 locale and
  the macOS certificate file; the launch shell (the account's, then `SHELL`, then `/bin/sh`) and
  its arguments (bash `--rcfile`, fish `--init-command`); whether the launch prints the ready
  marker; the default account and the attribution token. `HostLaunch` puts these together for
  the switch. Also the fish rewrite of a heredoc prompt launch.
- `shell.rs`: the OSC 133;A scanner, readiness per session (pending, ready, timed out after 15 s
  or 2 s on a `missing` profile, unsupported, cancelled), `shell-ready-evidence.json` in the app
  home with a late marker healing it, and the initial command: after the prompt with a separate
  Enter; without a marker after the output is quiet, with its echo checked and a Ctrl-U retype
  when a startup reader ate its first bytes; over 512 bytes sourced from a staged file that
  removes itself; the stale staged files swept.

One deliberate difference: host-service snapshots the login shell once at start and retries a
failed read for an hour; this host takes `git_env`'s snapshot, which it refreshes every minute.
The evidence file is written at once under its lock, since background writes shared one temporary
file and raced in a test.

Tests: 29 without a daemon, all pass, and the real daemon test. A recording
(`tests/terminal/record.ts`, run with Bun on host-service's own functions) covers the stripped
environment, the launch arguments, the marker check and the bootstrap for six shells and three
homes, three full environments, the fish rewrite of four prompt launches and three that are not,
and the scanner over seven chunk sequences; the Rust test matches it. Unit tests cover the
readiness states and the evidence, the echo rules, a command after the marker, a staged long
command and a cancelled one, and a retype after a mangled echo. The real daemon test now also
starts two `/bin/sh` terminals with initial commands, one staged, sees both run and the staged
file gone; it passed three runs in a row with no daemon left behind. Not tested: a real zsh,
bash or fish with Organon's wrapper files (the marker path runs against the fake pty only), and
`HostLaunch` itself, which reads the owner's login shell; 6-4d-4's E2E covers both.

One review round ([PR #398](https://github.com/viko-nexus/organon/pull/398)) found and fixed three
places where this host's threads differ from host-service's one: a timeout's held bytes could
come out after newer output (both now go out under the readiness lock), an echo could pass
before its listener was set (it is now set before the write), and the sweep of stale launch
files was never called (it now runs before the first staging). Also fixed: a command starting
with a non-ASCII character was never read as a heredoc prompt launch.

### 6-4d-2b-2 results

Done on 2026-12-19, not switched on. The emulator is the [`vt100`](https://crates.io/crates/vt100)
crate (MIT), chosen by the owner to try first (D-111); `alacritty_terminal` (Apache-2.0) is the
fallback if its differences matter. In `app-rs/crates/host/src/terminal/`:

- `modes.rs`: the pty daemon's `TerminalModes` and its control sequence scanner: DEC private
  modes, insert, mouse mode and encoding, the alternate screen, the kitty keyboard stacks, a
  sequence split across chunks, and `restore` from a daemon snapshot. The leaked input mode
  reclaimer is not ported: host-service only uses it when the daemon has no mode snapshot.
- `mirror.rs`: `VtMirror` (the `createModeTracker` that every session now gets by default): the
  preamble, focus and bracketed paste, the cursor, and the buffer as text with its scrollback of
  1000; `reconstruct_transcript` (`reconstructTerminalTranscript`: replay, viewport samples,
  overlap stitching, repaint cuts); `bound_transcript` and `bounded_session_transcript` from
  `session-handoff.ts`.
- `Terminals::snapshot` and `Terminals::transcript` (`snapshotSession` and `transcriptSession`):
  the agent's own transcript first through a new `Hooks::harness_transcript` (none until 6-4d-3),
  then the retained stream replayed, then the screen.

Known differences from xterm, kept on purpose:

- A resize does not reflow: widening keeps wrapped rows apart, and narrowing cuts them. The
  recording keeps one such case to show what xterm does, and the test skips it. Only the screen
  snapshot is affected: a transcript replays the retained stream at the current size, as
  host-service does.
- Lengths count characters where host-service counts UTF-16 units, so an emoji is one, not two.
- `vt100` drops a C1 control sent as UTF-8 (`U+009B` for CSI), which xterm obeys. The mirror
  rewrites them to their `ESC` forms first, including one split across chunks.

Tests: 32 without a daemon, all pass, and the real daemon test. A second recording
(`tests/terminal/record_mirror.ts`, run with Bun on host-service's tracker, the daemon's
`TerminalModes`, the transcript and the bounds) covers ten trackers over chunk feeds and resizes
(a shell with colours, scrollback past the screen, an alternate screen TUI, a pending wrap, wide
CJK and emoji, line wrap, a resize, erase, every mode family, and a restore from a daemon
snapshot), five transcripts (scrolling, repainted frames, a pager, CJK, colours), four bounds and
three screen transcripts; the Rust test matches all of them. (The recording is frozen since
phase 33: `record_mirror.ts` was deleted with host-service's tracker, D-138.) The real daemon test now reads a
snapshot and a stream transcript before and after a host restart; it passed three runs in a row
with no daemon left behind. Not tested: real TUIs (vim, htop, Claude Code) against the mirror,
which 6-4d-4's E2E covers.

One review round ([PR #399](https://github.com/viko-nexus/organon/pull/399)) found that a client
asking for a 65535 x 65535 terminal would make `vt100` allocate every cell and take the host down;
the mirror now keeps at most 1000 x 1000. The transcript's history is now cut in batches instead
of after every sample. Kept: snapshots page the scrollback under the session lock, which is a
few milliseconds at most, where host-service blocks its one thread for the same work.

### 6-4d-3a results

Done on 2026-12-19, not switched on. 6-4d-3 was split in three: 3a the port scanner, 3b the agent
store and its router, 3c the agent CLIs' session readers and `notifications.hook`. This part is
in `app-rs/crates/host/src/ports/`:

- `system.rs`: the process table (`ps -A -o ppid=,pid=`, as `pidtree` reads it), the trees of the
  sessions, `lsof` for the listening sockets, the terminal id in a process's environment
  (`ps -E` with the observed command cut off first), the tolerant exec (a non-zero exit keeps its
  output, a signal or the 5 s timeout does not), and the tree kill that escalates to `SIGKILL`
  after 2 s. A `System` trait stands between them and the scanner, for the tests.
- `mod.rs`: `Ports`, the `PortManager`: sessions and their generation (results only land on the
  registration they read), the ticker every 2.5 s, the idle cadence, the hint scan 500 ms after
  a server's startup line, one scan at a time with one follow-up that keeps a forced scan's
  bypass, the detached servers found through their environment, dedupe per port with the
  loopback address first, `port:add` and `port:remove` on a broadcast channel, `killPort` with
  every check it makes before it signals, `getAll` with labels, and the chats' terminals.
- `labels.rs`: `ports.json` parsed with host-service's messages, and the label cache that a
  change of the file's mtime or size refreshes.

Not ported, on purpose: the Linux `/proc` and Windows readers (Organon runs on this Mac only),
`ports.subscribe` and `/fwd`. The routes and the terminal hooks are joined at 6-4d-4, with the
inputs of `ports.getAll` and `ports.kill`. Two small differences: ports found in the same
millisecond list in any order, and names compare by code point, not by locale.

Found on the way: macOS hides the environment of a platform binary (`/bin/sh`, `sleep`) from
`ps -E`, as it does for host-service, so a detached server is found when it is a program such as
Node, not a system tool. And `ps -p` prints nothing at all when one pid is over 99999.

Tests: 21 in `ports`, all pass three runs in a row. Against a fake system they cover the `lsof`
and `ps -E` parsers, the trees, the detached resolver (orphans, nearest ancestor, unregistered
ids, unreadable ancestors, tree pids never read), `ports.json` and its cache, the ticker, the
idle cadence and the hints, a coalesced follow-up, a session replaced during a table or an
environment read, a failed read keeping the last ports, and every refusal of `killPort`. One test
uses the real system: this process's own listener through `lsof`, a Node child's environment
(with `TEST_NODE`), and a tree kill of a shell and its child.

One review round ([PR #400](https://github.com/viko-nexus/organon/pull/400)) found and fixed
four places where this host's threads or maps differ from host-service's one loop: a pid in two
terminals' trees went to whichever came first in a hash map (now the older terminal, as Node's
`Map` keeps insertion order); a stale hint task could clear a newer one's handle; a scan that
started during a stop could miss it; and events go out on a bounded channel, so a receiver more
than 1024 behind loses some (documented; the 6-4d-4 consumer resends a snapshot). One deliberate
difference was added: `ports.kill` refuses when the listener's tree holds another terminal's
shell, which host-service would end with it.

### 6-4d-3b results

Done on 2026-12-19, not switched on. This part is in `app-rs/crates/host/src/terminal_agents/`:

- `persistence.rs`: every query of host-service's `terminal-agents/persistence.ts` on
  `terminal_agent_bindings`: the end rules (a death gasp within 30 s of a detach, a kill of a
  resumable row), the resume candidate and its claim and unclaim, the transcript path that stays
  with its session, the resumed and move-stopped chains, the seed, the live reads joined on
  `terminal_sessions`, the sweep of defunct rows, and the agent config that can resume a row
  (by id, else the first by preset that is not a custom provider).
- `mod.rs`: `Store`, the `TerminalAgentStore`: the live bindings, the chats' bindings in their
  order, the subagent roster (at most 64 per terminal, stale ones pruned on read, only a
  `.jsonl` under home kept as a transcript path), the Generic and Claude subagent harnesses, and
  a broadcast of the workspace on every change.
- `sweep.rs`: the daemon-loss sweep, which marks a binding ended only when no daemon owns its
  terminal and its session did not change while it waited.
- `queries.rs`: `list`, `listByWorkspace`, `findActive`, `get`, `resumeCandidate`,
  `resumedSuccessor`, `seedResumeCandidate` and `clearWorkspaceStatuses`, with their workspace
  checks. They are joined to the procedures at 6-4d-4.

Moved: `resume`, `getOrCreate`, `accountRestartCandidates` and `restartAccountSessions` start an
agent, so they wait for `agents.create` in 6-4e. The transcripts, the session readers, the Codex
subagent rules and `notifications.hook` are 6-4d-3c.

Found on the way: SQLite's `update ... returning` takes the bare column names, not the table
alias that the `select` queries use.

Tests: 12 in `terminal_agents`, on a migrated temporary database. They cover the end rules,
the claim race and the successor chain, the resume config with a custom provider skipped, the
seed and its refusals, the live reads and the sweep, the resume state across `Attached`, session
changes, agent swaps and stragglers, the transcript path, the chats' order behind the terminal
rows, the subagent roster with the parent session check and the trusted paths, and the
daemon-loss sweep with a session that changes while it waits.

One review round ([PR #401](https://github.com/viko-nexus/organon/pull/401)) found four
differences from host-service's single loop, all fixed: `record_event`, `end_binding` and
`clear_workspace_statuses` released the store's lock before they wrote the row, so a concurrent
event could write out of order or stamp a live row ended (the lock is now held across the write,
always taken before the database's); and a parent with an empty session id dropped every child
hook, where host-service skips the session check.

### 6-4d-3c results

Done on 2026-12-19, not switched on. This part is in `app-rs/crates/host/src/terminal_agents/`:

- `harness_sessions.rs`: host-service's `harness-sessions/`. Where Claude (`CLAUDE_CONFIG_DIR`,
  its project folder name, then a search by id) and Codex (`CODEX_HOME`, the newest rollout of a
  thread) keep a session, under the launch account first and the default one second; the turns
  read back for a handoff, from a tail that widens up to 128 MiB until the budget is met; the
  reported path, read only when it is under home and names the session; and whether Claude,
  Codex, OpenCode (its SQLite, read-only) or Pi still keep a session.
- `subagent_transcript.rs`: the subagent pane's entries from Claude's child files and Codex's
  child rollouts, the generic parser that tells them apart, the tool input summaries, the 2 MiB
  tail, and Claude's `.meta.json` description. The Codex subagent harness joins the store.
- `hook.rs`: `notifications.hook` with its input limits, the event names (`mapEventType`), the
  attribution token check, the subagent path, the account capture rule and the transcript path.
  What a recorded event sets off goes through an `Effects` trait that does nothing until 6-4d-4.
- `Store` gains `harness_session` (`terminalHarnessSession`, with the default account's folder
  for a Claude or Codex preset and the agent config's own env over it),
  `live_harness_transcript` for the terminal's handoff, `get_subagent_transcript` and
  `record_transcript_path`; `queries::transcript` answers `terminalAgents.transcript`.
- `js::parse_iso`: `Date.parse` for the ISO times in the session files.

Two small differences, both commented: characters are counted as code points where host-service
counts UTF-16 units, and a non-string tool input is printed by `serde_json`, which keeps `1.0`
where `JSON.stringify` writes `1`.

Tests: 22 in `terminal_agents` (11 new) and one in `js`. A recording of host-service's own
parsers (`tests/terminal_agents/record.ts` on `scenario.json`) is matched for the handoff turns,
the subagent entries and descriptions, the tool summaries, Claude's project folder names
(including NFC, an emoji and the hashed long form) and every hook event name. The rest run on
temporary homes: Claude's account and default stores, the reported path's checks, Codex's newest
and compressed rollouts, OpenCode's and Pi's stores, the widening tail with a line cut by the
first read, a terminal's session under its agent's own account, a subagent's transcript and
description, and the hook's ignore rules, account capture, transcript path and end.

One review round ([PR #402](https://github.com/viko-nexus/organon/pull/402)) found and fixed: a
timestamp with non-ASCII digits panicked `parse_iso` (the regex now takes `[0-9]` only); a FIFO at
a recorded or found path would block the open (only regular files are read); the `.meta.json`
sidecar is read up to 1 MiB; a line longer than a tail read is moved, not copied; and the
attribution token's secret, if `/dev/urandom` cannot be read, was all zeros and forgeable, so no
token is given then. Kept as host-service has it: a subagent's transcript path is any `.jsonl`
under home that the unauthenticated hook names, shown only in that subagent's pane.

### 6-4d-4a results

Done on 2026-12-19, not switched on. 6-4d-4 is split in three: host-service calls the terminal
layer from about 40 files (workspace setup and teardown, cleanup, project deletion,
`agents.create`, panes, page watch, the chat bridge), so its side is 6-4d-4b, and the switch with
its E2E is 6-4d-4c.

- `terminal_layer.rs` joins what 6-4d-1 to 6-4d-3 ported, as host-service joins it: the
  supervisor (Electron run as Node, `ELECTRON_RUN_AS_NODE=1`), the sessions with the production
  launch, the shell-ready evidence, the harness transcript from the agent store, the port scanner
  fed by the sessions' pids and output, the daemon-loss sweep, and the reaper. It starts once the
  original answers, as the pull request runtime does, since the store loads rows from the
  migrated database. It runs only with `ORGANON_NEXT_TERMINALS=1` and
  `ORGANON_PTY_DAEMON_SCRIPT_PATH`; the desktop sets neither yet, so nothing changes in the app.
- `/terminal/*` is answered by the layer behind `wsAuth` (the bearer or a `token` query), and by
  the original until the layer runs. A CORS preflight still goes to the original.
- `procedures/terminals.rs` answers `terminal.*` with `daemon.*`, the `terminalAgents` reads and
  transcripts with `seedResumeCandidate` and `clearWorkspaceStatuses`, `notifications.hook`
  (public) and `ports.getAll` and `ports.kill`. Input zod would refuse (an unknown agent id, a
  null, a colour that is not `#rrggbb`) goes to the original. `send` to an agent's terminal
  cleans and brackets the prompt and writes only while the same launch runs
  (`sanitizePromptForPty`, `matchesAgentBinding`); a chat's message still goes to the original.
  `SERVICE_UNAVAILABLE` joins the error codes.
- Not yet: `resume`, `getOrCreate` and the account restarts (they start an agent, 6-4e), the
  event bus messages and the hook's effects (6-4d-4b).

Tests: a real daemon in the scratch folder, through the procedures: create, list, input and the
screen, a wrong workspace, `send` to the shell, a hook that binds Claude, the binding read back,
a bracketed `send` to the agent, ports, the daemon's health, and the kill that ends the binding
as disposed. Three runs, no daemon left behind (the reaper stops before the daemon, or its next
pass starts another). The front door: `/terminal/*` and `terminal.list` with the layer, the
bearer and `token` checks, and `/terminal/*` to the original without it. Unit tests for the
prompt cleaning, the colours, the agent ids and the binding match.

One review round ([PR #403](https://github.com/viko-nexus/organon/pull/403)) found two points.
Fixed: the hook's `preview` was cut at 4,000 code points where host-service's `slice` cuts at
4,000 UTF-16 units, so text with emoji kept up to twice as much (`js::slice_utf16`). Kept as
planned: the hook still runs with no effects (no chime, status, notification or account
capture). They are 6-4d-4b, and the flag stays off until 6-4d-4c, so the app sees no change.

### 6-4d-4b-1 results

Done on 2026-12-19, not switched on. 6-4d-4b is split in two: what the Rust layer tells
host-service (this part), and host-service's callers that reach the Rust layer (6-4d-4b-2).

- `terminal_layer.rs` gains a `Notifier`: one queue to the bridge, sent in order, so the copy of
  a workspace's bindings arrives before the lifecycle event that host-service's readers act on.
  The hook's `LayerEffects` send `agentBindings` then `agentLifecycle` (`fanOutAgentLifecycle`
  there: `agent:lifecycle`, workspace activity, naming and the linked task) and
  `agentBindingsChanged`. Every change of the store sends the copy again, an exit sends
  `terminalLifecycle` (`page-watch` listens to it), and the port scanner's adds and removes send
  `portChanged`, which host-service labels as its own scanner's events.
- The account capture posts to the new `/front-door/session-account` on host-service, which runs
  `captureSessionAccount` and answers as a tRPC call does (`{result:{data}}`), so it reuses
  `Bridge::call`. `NoEffects` is gone.
- host-service: `TerminalAgentStore.replaceTerminalBindings` keeps the copy in memory only (Rust
  writes the database), and emits `change` so `waitForBinding` still wakes. `broadcastPortChanged`
  is public.
- Not yet: host-service still starts its own supervisor, reaper, scanner and store, and its
  callers still use them (6-4d-4b-2). The flag stays off.

Tests: a hook on a layer with no daemon reaches a fake bridge, the copy before the lifecycle; the
real-daemon test still passes with no daemon left behind. host-service: the copy replaces the
workspace's agents and wakes `change`, the four other kinds broadcast what the original's own
terminals do, and `/front-door/session-account` needs the secret and answers in tRPC's shape.

One review round ([PR #404](https://github.com/viko-nexus/organon/pull/404)) found five yellow
points. Fixed: a batch with `agentLifecycle` was retried after a slow answer or a 5xx, so the
chime and the workspace activity could run twice; it now goes once (10 s). A lagged change
stream dropped copies; on a lag every workspace in `terminal_agent_bindings` is copied again.
Kept: host-service builds its store from the database when it starts (`load`, the same rows
Rust's `persistence::load` reads), so a restarted host-service needs no copy from Rust; a hook
sends the copy twice (with the lifecycle, for the order, and from the change stream), one indexed
read each; the account capture keeps its 10 s bound, so a stuck host-service cannot hold a hook
(host-service's own path has none; the capture reads local profile files).

### 6-4d-4b-2a results

Done on 2026-12-19, not switched on. 6-4d-4b-2 is split in two: the API host-service's callers
use (this part), and the callers switched to it under the flag (6-4d-4b-2b).

- `terminal_api.rs` answers `POST /next/terminals/{action}` with the host secret (401 without,
  503 when the layer does not run, 404 for an unknown action, 400 for input the function would not
  take). The actions and what they answer: `create` (`{terminalId, status}` or the
  `TerminalSessionError` host-service's `createTerminalSessionInternal` returns), `dispose`,
  `disposeAndWait`, `disposeWorkspace`, `list`, `alive` (`isAgentTerminalAlive`), `sendAgent`
  (`sendAgentMessage`, with the caller's `expectedAgent`), `recordEvent` (with `chatSessionId`,
  the copy of a chat host-service runs), `updateChat`, `endChat`, `markDisposed`, `markExited`,
  `findActive`, `portsUpsert`, `portsUnregister`, `portsHint`, `portsChat` and `invalidateLabels`.
- `Binding` and `Subagent` read JSON as well, for `expectedAgent`.
- host-service: `terminal/rust-terminals.ts`, one method per action; a failure an action returns
  as a value stays a value, one from an action that returns nothing throws.

Tests: the API without a daemon (an agent's event and `findActive`, a chat's copy and its end, a
send to an agent another launch replaced, `markDisposed`, `list`, a failed `create`, refused
input, an unknown action); the front door's auth and status codes; the client's paths, secret and
failures.

One review round ([PR #405](https://github.com/viko-nexus/organon/pull/405)) found one red and
four yellow points. Fixed: `list` left out exited sessions unless asked, where
`listTerminalSessions` includes them unless told not to; `sendAgent` had no check that the agent
belongs to the caller's workspace (`SESSION_WRONG_WORKSPACE`, as `sendAgentMessage` answers); the
client read a failed `findActive` as no agent instead of throwing. Checked, no change: `dispose`
ends the agent's binding itself (`Terminals::dispose` stamps it ended before the kill). Kept: a
partial `expectedAgent` reads with defaults (an absent `endedAt` counts as live), as
host-service's own caller always sends a whole binding.

### 6-4d-4b-2b results

Done on 2026-12-19, not switched on: the desktop sets neither `ORGANON_NEXT_TERMINALS` nor the
daemon script yet (6-4d-4c).

- `createApp` hands the terminals to Rust when the front door is set and
  `ORGANON_NEXT_TERMINALS=1` (`terminal/hand-to-rust.ts`). Then:
  - `startTerminalReaper` starts nothing; the Rust layer reaps its own terminals. The daemon
    starts only when a terminal is first used here, and nothing here uses one.
  - The store's `recordEvent`, `markTerminalDisposed` and `markTerminalExited` go to Rust only;
    host-service's copy comes back over the bridge (6-4d-4b-1). Chats stay here and are copied
    there (`recordEvent` with `chatSessionId`, `updateChat`, `endChat`).
  - The port scanner's `upsertSession`, `unregisterSession` and `checkOutputForHint` (the chats'
    terminals) go to Rust's scanner, with `portsChat` for a chat's terminal.
  - `disposeSession`, `disposeSessionAndWait`, `disposeSessionsByWorkspaceId`,
    `isAgentTerminalAlive` and `sendAgentMessage` call Rust. `sendAgentMessage` checks the
    delivery permit once before the send. Workspace setup, command terminals, `agents.create`
    and the resume paths call the new `createTerminal` (only the id). Panes and page watch read
    `listTerminalSessionsAsync`. Workspace cleanup also clears Rust's port labels.
  - Teardown runs in Rust's new `run` action: a hidden terminal runs the command to its end or is
    killed at the timeout, and the answer has the exit code and the last 4,096 bytes of output.
    A killed command reports no signal (shortcut in `terminal_api.rs`).
- The client queues the store's and scanner's writes in the order they are made, and every
  other call waits for the writes made before it, so a binding marked disposed is so before its
  terminal is killed.

Tests: the real daemon runs a teardown to exit 3 and kills one at 500 ms, with no daemon left
behind. host-service: the store's writes reach Rust in order and do not change the local copy,
the chats stay here and are copied there, the chats' ports go there, `isAgentTerminalAlive` and
`disposeSessionsByWorkspaceId` answer from Rust, and `runTeardown` maps a finished, a timed-out
and a failed run. The affected suites (teardown, page watch, panes, agents, terminal agents,
workspace creation and cleanup, reaper, bridge, store) pass, except
`ai-workspace-names-process.test.ts`: its database stub has no `.all()` for
`resolveHostAgentConfig`, and neither that test nor the code it runs is touched here (not rerun on
`main`).

One review round ([PR #406](https://github.com/viko-nexus/organon/pull/406)) found two red, five
yellow and three open points. Fixed:
- Red, both with one cause: while the Rust layer was starting, its procedures and routes went to
  host-service, which had already handed its terminals over, so a terminal made then ran on
  host-service's own daemon and a snapshot or transcript of a Rust terminal failed. Now the front
  door marks the layer as starting (`Bridge::expect_terminals`), and `terminal.*`,
  `terminalAgents.*`, `ports.*`, `notifications.hook`, `/terminal/*` and `/next/terminals/*` wait
  for it (up to 20 s), then answer `SERVICE_UNAVAILABLE`. A layer that fails to open clears the
  mark, so host-service answers as before.
- `isAgentTerminalAlive` answers `false` when the Rust host cannot be reached, as before.
- Teardown turns an unreachable Rust host into a failed run, and its call waits for the command's
  timeout plus 15 s (both limits were 60 s).
- A write waits at most 5 s, and a call waits at most 5 s for the writes before it, so a stuck
  Rust host cannot hold every later call behind its queue.

Checked, no change: Rust's dispose writes the disposed row and ends the binding; no converted
caller passes a size to `createTerminal`. Kept: the store's terminal copy changes only when the
bridge's copy arrives, not at the write; subagent events and `clearWorkspaceStatuses` here are
host-service's own hook and procedure, which only run when the Rust host hands a call back; the
Rust reaper sweeps every row, including those made before the flag.

### 6-4d-4c results

The desktop switch, 2026-12-19 ([PR #407](https://github.com/viko-nexus/organon/pull/407)).
With the front door, the coordinator gives host-service `ORGANON_NEXT_TERMINALS=1` and
`ORGANON_PTY_DAEMON_SCRIPT_PATH` (`pty-daemon.js` next to `host-service.js`). The front door gets
them through the same environment. `next-terminals-off` in the app home, or a front door that
failed to start, keeps terminals on host-service.

E2E on the dev app (debug Rust host through `ORGANON_DEV_FRONT_DOOR`, a scratch folder project,
the tRPC and WebSocket calls the renderer makes, `ORGANON_PTY_DAEMON_ADOPT_IN_DEV=1` so a
restart adopts the daemon as production does):

- The Rust host spawns the pty daemon; both processes have the flag. `terminal.launchSession`
  with a heartbeat loop, `terminal.createSession`, `terminal.send` and `terminal.list` work;
  `ports.getAll` shows a port opened in a terminal.
- Host-service killed with SIGKILL: the coordinator restarts both, the new Rust host adopts the
  same daemon, the heartbeat keeps going, and `send` reaches the old shell.
- Off file, then a restart: host-service owns terminals again and adopts the daemon the Rust host
  started; a new terminal opens there. Off file removed, then a restart: the Rust host adopts
  terminals from both modes, and `terminal.killSession` disposes one.
- **Bug found and fixed:** a WebSocket attach (`/terminal/{id}`), which every terminal pane
  uses, answered 500 through the front door: axum gave the layer's handlers the front door's
  `{*rest}` capture as well, so `Path<String>` failed. The same hit `DELETE
  /terminal/sessions/{id}`. The handlers now read `terminal_id` from all path parameters; a
  front door test covers both. After the fix, an attach typed into a shell and read its output.

Review (one round): kept the daemon script always next to `host-service.js`, no longer an
inherited `ORGANON_PTY_DAEMON_SCRIPT_PATH`, so a stale shell export cannot reach the Rust layer.
Answered with evidence: after an early front door failure, host-service alone adopts the daemon
the Rust host started (same namespace; the off-file step above saw the same daemon pid adopted).

Not checked: the renderer UI itself (xterm in a pane), agent hooks with a real agent (would
spend quota), teardown `run` (covered by the real-daemon test only), and a full app quit
followed by a new version (the install gate requires no open Organon terminal).

Installed check, 2026-12-19 (install-407): the installer's terminal check failed. The Rust host
looked for `pty-daemon.js` with a plain file check, but in the packaged app the script sits inside
`app.asar`, which only Electron reads; the dev app runs from unpacked `dist/main`, so the E2E did
not show it. Terminals had no daemon; the installer's rollback was deferred because a chat was
active, so the PR 407 build stayed installed until the fix. Fixed in
[PR #408](https://github.com/viko-nexus/organon/pull/408): a script inside an existing `.asar`
archive counts, as Node's check under Electron already did.

The PR 408 build (merge `0be3e866`) installed 2026-12-19 20:04 and passed the installer's checks,
including the new terminal check: host-service has `ORGANON_NEXT_TERMINALS=1`, and the pty daemon
(`bootstrap OK` in front-door.log) is a child of `organon-next-host`. The terminal UI of the
installed app was not exercised. Rollback: the PR 394 bundle is kept in `install-407`; the off file
`next-terminals-off` returns terminals to host-service at the next start.

### 6-4e-1 results

`panes` in Rust, 2026-12-19, not switched on. `procedures/panes.rs` answers `panes.*` only with
`ORGANON_NEXT_PANES=1` and the terminal layer running; otherwise the original does, as before.

- Every op goes to the desktop's `POST /pane-layout` on the browser bridge
  (`BROWSER_BRIDGE_URL`, `BROWSER_BRIDGE_SECRET`), with `bridgeFetch`'s error codes and the
  "too old" answer for a bare 404. Without the bridge: `PRECONDITION_FAILED`; an unknown
  workspace: `NOT_FOUND`.
- Each terminal pane gets `terminalTitle` (the session's title without a leading glyph) and
  `agent` (`agentRunState` of the binding's last event), from the layer's terminals and agent
  store, in the main area and the sidebar.
- `split` and a terminal `newTab` check that the terminal is this workspace's
  (`requireWorkspaceTerminal`). `open` resolves `file` and `changes` paths inside the worktree
  after symlinks (`resolveOpenPath`).
- Stay the original's: `newTab` for a chat (`sessionId`), and `close` of a pane whose terminal
  would end, since that closes its chats in the chat runtime. The close reads the layout first,
  so nothing is applied twice. Input zod would refuse goes to the original.
- Shortcut: an unreachable desktop reports reqwest's error text after the same
  `Desktop app unreachable:` prefix.

Review (one round): the titles and agent states are now read before the op goes to the desktop,
so a failure there cannot follow an applied op and invite a retry (the original reads them after);
a 404 with an empty `error` counts as "too old", as `!detail` does. Kept: titles from the layer's
in-memory sessions, which is what host-service's own Rust client reads too; error text when the
database is unreadable; a non-object close reply is an error.

Tests: unit tests for titles, details, open paths and run states; a front door test with a fake
desktop: off by default, list with details, split, a terminal of another workspace, an unknown
terminal, both ids, a chat tab and a bad ratio to the original, an unknown workspace, a desktop
404, close with and without the terminal, and `open` inside and outside the worktree.

The switch, 2026-12-19 ([PR #412](https://github.com/viko-nexus/organon/pull/412)): the desktop
gives `ORGANON_NEXT_PANES=1` with `ORGANON_NEXT_TERMINALS=1` (panes need the terminal layer), and
`next-terminals-off` turns both off. E2E on the dev app with the debug Rust host, through the
front door as the CLI calls it: the front door had `BROWSER_BRIDGE_URL` and both flags;
`panes.list` (an empty layout), a terminal `newTab`, `split` with a second terminal, a shell
title `◑ Build log` shown as `Build log`, `open` of a worktree file and a refused `/etc/hosts`,
`sidebar`, and `close` with `keepTerminal` were all answered in Rust (`/next/stats` listed no
`panes` call for the original). A `close` that ends its terminal went to host-service, which
killed it. Not exercised: a chat `newTab` (the original's), an agent's state in a pane.

Installed 2026-12-19 20:34 (PR 412 build, merge `5d2d70b4`) and verified by the installer:
signature, bundle hashes, local API, chat read, `ORGANON_NEXT_TERMINALS=1` and
`ORGANON_NEXT_PANES=1` on host-service, and the pty daemon a child of `organon-next-host`. The
first try stopped before replacing the app ("App or daemon restarted"): the installer stopped the
idle daemon while the quitting app's Rust host still ran, and its supervisor started a new one.
The installer now waits for host-service and the Rust host to end before it stops the daemon.

### 6-4e-2a results

The launch command builder in Rust, 2026-12-19. `terminal_agents/launch.rs` is host-service's
`buildTerminalAgentLaunch` (`trpc/router/agents/agents.ts`) with the shared model, effort and mode
catalogs (`agent-models.ts`) and prompt builders (`agent-prompt-launch.ts`). Nothing calls it
yet; `agents.run` joins it in 6-4e-2b behind its own flag.

- The catalogs are `agent_launch_catalog.json`, written by
  [app-rs/scripts/agent-launch.ts](../../app-rs/scripts/agent-launch.ts) from the TypeScript
  original. The same script writes `agent_launch_vectors.json`: what the original's builders and
  validators return for 323 model and effort choices, every launch mode, 45 commands through
  shell-quote's `parse`, quoting, and 21 full agent commands. The Rust tests replay them.
- The CLI bundle workflow runs the script with `--check`, so a catalog change in `app/` that
  skips the script fails CI instead of Rust refusing a newly added model.
- `hasShellSyntax` is a port of shell-quote 1.11's chunker and word scanner, as far as whether
  `parse` returns only strings; its `Bad substitution` error stays an error.
- `resolve_agent_config` now reads every launch column, and the config's env keeps the object's
  own key order, so the env prefix reads as the original's (`{ ...account, ...config, ...model }`).
- An attachment's path is handed out with the metadata stamped as used, as `handOutAttachment`
  does, without the size limit a chat's inline read has. A media type the original would refuse
  with an error, and an unreadable metadata file, stay the original's answer.
- Chat launches (`surface: "chat"`) are not here: they stay with host-service until phase 20.

Review (one round): a fork id with `$$`, `$&`, `` $` `` or `$'` now expands as JavaScript's
`replaceAll` with a string replacement does (vectors added); a default-account pointer the
original cannot read, and a failed read or write of the Claude instructions, go to the original
instead of launching on the user's own login or reporting other error text; the instructions are
trimmed as JavaScript's `trim` does. Kept: `ambientCodexHome`'s `path.resolve` of `CODEX_HOME`
(a trailing slash stays), as before in the terminal launch, and the pointer file the original
writes when only the old column holds a choice.

Tests: the vectors (selections, modes, launch presets, shell syntax, quoting, command text, env
prefix, commands, resume and fork refusals), a spread's key order, and launches on a migrated
temporary database: config env and model and instruction args, cleared instructions, an unknown
agent, a bad model, both resume and fork, a missing and a present attachment, and a fork the
agent no longer has.

### 6-4e-2b results

`agents.run` for terminal agents in Rust, 2026-12-19, not switched on. `procedures/agents.rs`
answers only with `ORGANON_NEXT_AGENTS_RUN=1` and the terminal layer running; otherwise the
original does, as before.

- An unknown or archived workspace: `NOT_FOUND` with the original's text.
- `continueTerminalId`: when the named terminal still runs the same agent (by its definition, or
  by the binary its hook reports), the prompt is sent into it as `terminal.send` does, and the
  answer names that terminal. A terminal that holds a chat goes to the original. Any other case,
  or a send that fails, launches as usual.
- A launch builds the command with 6-4e-2a's builder, starts a terminal in the layer with it as
  the initial command, and binds a resumed session's id to the new terminal at once
  (`bindResumedSession`, built-in agents only).
- Stay the original's: `surface: "chat"` (the chat runtime runs it), a session workspace (no
  project), whose folder must first be trusted in the agent's own store (`seedAgentFolderTrust`),
  and input zod would refuse.
- `agents.run` and the `panes` writes are now in the front door's list of mutations, so a batch
  that holds one goes to one host in order, and a GET of one is the original's to refuse.

Review (one round): a session workspace now goes to the original before any continue, so the
original never types a prompt Rust already typed; a failed read of the bindings is an error, not
a launch. Kept as a shortcut: a send that fails after typing, followed by a launch only the
original can build, types the prompt twice. `send_agent_message` still reads the store on the
async thread, as `terminal.send` does.

Tests: unit tests for the binary match and the input; a front door test: off by default, an
unknown and an archived workspace, a bad model, an unknown agent, a chat, a session workspace and
bad input to the original, and a continued terminal with no agent that launches (the test host
has no pty daemon, so the launch ends at the terminal layer).

The switch, 2026-12-19: the desktop gives `ORGANON_NEXT_AGENTS_RUN=1` with the terminal flags, and
`next-terminals-off` turns them all off. E2E on the dev app with the debug Rust host, through the
front door as the CLI calls it, with a test agent config (preset `claude`, command
`sh -c 'echo AGENT-E2E "$0" "$@"; exec cat'`) in a scratch folder project:
- A launch with a prompt: Rust answered (`/next/stats` listed no `agents.run` call for the
  original), the terminal ran the command with the instructions file from `HOST_MANIFEST_DIR`
  and the prompt quoted last.
- After a `Start` hook bound `claude` to that terminal, a run with `continueTerminalId` sent
  `second prompt` into the same terminal (it appeared in `cat`'s echo), and no second terminal
  started.
- A bad model: `BAD_REQUEST` with the original's text. A resume: a new terminal with
  `--resume old-session`, bound at once (`Attached`, `agentSessionId` `old-session`).
- `surface: "chat"` went to the original, which started a chat; it stopped at "Authentication
  required" (the test home had no login).

Installed 2026-12-19 23:01 (PR 416 build, merge `f1eb7e24`) and verified by the installer:
signature, bundle hashes, local API, chat read, and `ORGANON_NEXT_TERMINALS=1`,
`ORGANON_NEXT_PANES=1` and `ORGANON_NEXT_AGENTS_RUN=1` on host-service. Not exercised in the
installed app: a real Claude or Codex launch through Rust.

### 6-4e-2c results

`terminalAgents.resume`, `getOrCreate`, `accountRestartCandidates` and `restartAccountSessions`
in Rust, 2026-12-19, not switched on. `procedures/agents/resume.rs` answers them only with
`ORGANON_NEXT_AGENT_RESUME=1` and the terminal layer running.

- `resume`: the candidate is claimed once (the same atomic `end_reason` flip), its agent config
  must have resume args, and a session still at `Attached` whose harness store has no
  conversation launches fresh. The launch is `agents.run`'s own Rust path with an empty prompt.
  After it: `resumed_into` is stamped, the dead terminal is disposed, its binding marked
  disposed, and a `resumed` `terminal:lifecycle` event goes through the bridge so every pane
  follows. A failed launch gives the claim back. Concurrent callers for one terminal share one
  run, which goes on when they leave, as the original's promise does.
- What the launch leaves to the original (a session workspace, a launch only it can build)
  gives the claim back first and goes to the original, which claims it again.
- `accountRestartCandidates`: live, non-chat bindings with a session id whose config is the
  provider's and can resume.
- `restartAccountSessions`: each candidate is ended crash-style, killed, and resumed as above.
  When any candidate runs in a session workspace, the whole call is the original's, before
  anything is killed. Kept as a shortcut: a launch only the original can build (an unreadable
  account pointer or instructions) is left for the next pane that asks, as the original leaves
  a failed one.
- `getOrCreate`: the live binding, or a new terminal running the trimmed `initialCommand` and a
  wait of ten seconds for the agent's first hook (`TIMEOUT` with the original's text, and the
  terminal disposed). Concurrent callers for one agent share one launch.
- The bridge takes the `resumed` lifecycle event (`front-door-bridge.ts`), so it must ship with
  or before the switch.

Review (one round): the session-workspace check before a restart kills anything (it was after,
so a session workspace's agent with no pane stayed dead), and a coalesced run now takes its own
entry out of the map when it ends, not a waiting caller. Noted, not changed: Rust and the
original coalesce apart, so in the moment Rust holds a claim it gives back, the original's
caller gets `resumed: false`; the claim is atomic, so no session is lost or launched twice.

Tests: a front door test, off by default; with the flag, an unknown terminal and a config
without resume args (`resumed: false`, claim given back), a session workspace to the original
with its claim given back, a failed relaunch that leaves the session resumable, the restart
candidates, `getOrCreate` with a live binding and with a new terminal, a restart whose relaunch
fails, and input zod would refuse. A bridge test for the `resumed` event.

The switch, 2026-12-19: the desktop gives `ORGANON_NEXT_AGENT_RESUME=1` with the terminal flags,
and `next-terminals-off` turns it off with them. E2E on the dev app with the debug Rust host,
through the front door, with the 6-4e-2b test agent config (resume args `--resume`):
- `accountRestartCandidates` listed the bound terminal; `getOrCreate` for `claude` gave its
  live binding (`created: false`).
- `restartAccountSessions` for `claude` restarted it: a new terminal ran
  `--resume sess-1`, the old binding ended `resumed` with `resumed_into` set, and
  `resumedSuccessor` named the new terminal.
- An agent ended under its terminal (`cat`, then the shell, exited): two concurrent `resume`
  calls got the same `{resumed: true, terminalId}`, one terminal started, and the event socket
  carried `terminal:lifecycle` `resumed` with the new terminal and label.
- `getOrCreate` for `pi` with no hook: `TIMEOUT` after ten seconds with the original's text and
  the terminal disposed; with a `Start` hook during the wait: the binding, `created: true`, the
  trimmed command in the terminal.
- `/next/stats` listed no `terminalAgents` call for the original.
- Seen, as the original does it: a binding recorded by a resume has no definition id, so a
  second resume resolves the preset's first config (the built-in Claude) rather than the test
  agent. That relaunch ran the real `claude` in the test home, which had no login; it was
  killed at once and sent no prompt.

Installed 2026-12-20 00:41 (PR 419 build, merge `f2be78f4`) and verified by the installer:
signature, bundle hashes, local API, chat read, and `ORGANON_NEXT_TERMINALS=1`,
`ORGANON_NEXT_PANES=1`, `ORGANON_NEXT_AGENTS_RUN=1` and `ORGANON_NEXT_AGENT_RESUME=1` on
host-service. Not exercised in the installed app: a real resume or account restart.

### 6-4e-3a results

`workspaceCleanup.inspect` in Rust, 2026-12-20, not switched on. `procedures/workspace_cleanup.rs`
answers it only with `ORGANON_NEXT_WORKSPACE_CLEANUP=1` and a host database.

- `inspect`: the workspace and its project (a deleted project still counts) are read as
  `isLocalCheckoutWorkspace` reads them. A workspace whose path is the project's checkout after
  `realpath`, or whose type is `local`, shares the checkout: no git, no warnings. Otherwise
  `git status --porcelain -b -u --null` (simple-git's `status()`) gives `hasChanges`, and
  `rev-list --count HEAD --not --remotes` gives `hasUnpushedCommits`; a session's one commit is
  its baseline. Git failures, a missing workspace, or fifteen seconds without an answer give no
  warnings, as the original's `catch` does. Input zod would refuse goes to the original.
- The teardown runner for 6-4e-3b: `resolveTeardownCommand` (the `[archive]` phase, workspace
  files before the main checkout's: `config.toml`, v1 `config.json`, `config.local.json`,
  `teardown.sh`) and `runTeardown`'s `rustTerminals().run` branch, as a `TeardownResult`. A
  config the original may read differently or calls invalid is the original's, so `destroy`
  can hand the call back before it archives anything. Nothing calls the runner yet.
- The v1 and TOML config loaders take the workspace's checkout now; the existing callers pass
  none, so `shouldShowSetupCard` and `getWorkspaceRunDefinition` are unchanged.

Review (one round): an empty worktree path now counts as no worktree, as the original reads it;
before, its config files resolved against the host's own folder. Noted for 6-4e-3b: a teardown
config that is the original's call must hand the whole `destroy` back, never become `skipped`.

Tests: `inspect` on an untracked file with a commit on no remote, a session's first commit, the
project's checkout by path and by type, a missing worktree and a missing workspace; input zod
would refuse; the teardown command's sources in order, quoting, and an invalid TOML; every
`TeardownResult` shape; the flag.

### 6-4e-3b-1 results

The bridge pieces a Rust `destroy` needs from the original, 2026-12-20. Nothing in Rust calls
them yet (6-4e-3b-3 will).

- **Shared delete/restore lock.** `POST /front-door/workspace-delete` (host secret, 64 KiB body)
  with `{action: "claim", workspaceId, claim}` puts the workspace in the original's own
  `destroysInFlight` under Rust's claim id. The answer is `{claimed: true}`, or `{claimed:
  false, busy: "delete" | "restore"}`; the same claim again is a success, so a claim whose
  answer was lost can be retried. So a Node destroy (and the startup reconciler) and
  `workspaces.restore` are refused while Rust holds it, and the other way round, with the
  original's CONFLICT texts. `{action: "check", ...}` answers `{held}`, and `{action:
  "release", ...}` frees it only with its own claim id. A claim Rust never releases lapses
  after ten minutes, longer than one destroy's time limits added up (naming wait, 15 s
  preflight, 60 s teardown, 120 s worktree removal). The lock lives in host-service's memory:
  after its restart, or a lapse, the other side may act, so 6-4e-3b-3 checks the claim before
  each irreversible step and must finish within ten minutes.
- **Archive side effects.** The `workspace` message takes `change: "deleted"`: the original
  cancels the title job, clears the naming state and broadcasts `workspace:changed` `deleted`
  with `workspace: null`, through the same `emitLocalWorkspaceDeleted` its own
  `archiveLocalWorkspace` now calls. A row that is still live is left alone. Un-archive is the
  existing `workspace`/`created` message.
- **Closing chats.** `{action: "closeChats", workspaceId}` runs `runtime.closeChats` and answers
  its error message, which Rust turns into the original's warning. It covers the original's
  chats and the native chats Node knows through terminal bindings, not native chats with no
  pane or older chats in a terminal, so 6-4e-3b-3 also closes the workspace's native chats from
  `native_chat` itself.
- No telemetry to port: the delete events were removed with host-service telemetry
  (`c8ae714703`).

Review (one round): the claim id now comes from Rust and a repeated claim succeeds (a lost
answer locked the workspace for ten minutes); a `check` action for the steps of 3b-3; a
`deleted` message for a live row does nothing; only an explicit `error: null` from
`closeChats` is success, and a Rust timeout there is a warning; tests for a lapse that must
not free a newer claim, an unauthenticated claim that takes no lock, and the request bodies.

Tests: the bridge tests cover the `deleted` message against `archiveLocalWorkspace`, the route's
secret and actions, the lock refused both ways and between two claims, release by claim id, a
lapsed claim, and `closeChats` success and failure. Rust: the client methods' requests and
answers.

### 6-4e-3b-2 results

The disk and git operations of `destroy` in Rust, 2026-12-20, not called yet
(`procedures/workspace_cleanup/ops.rs`). Proved on scratch repositories only (D-59).

- **Guarded deletes.** The saga gets three helpers that run the root guard and the delete
  together off the async threads: the managed sessions root (plain `rm -rf`), the project's
  worktrees root with the repository gone (plain `rm -rf`), and the same root for a worktree
  git no longer tracks (`removeDirectoryTree`). The guards and the bare deletes are private, so
  no delete runs without its guard. The guards resolve both prefixes through symlinks as the
  original does, need the path strictly inside a root that is strictly inside the base, and
  refuse a relative or empty path or base rather than resolving it against the Rust host's
  folder. A top-level link is removed, never followed.
- **`removeDirectoryTree`'s recovery pass** opens each folder without following links and
  restores the owner's access through that open folder, so a folder swapped for a link in the
  meantime cannot widen a target outside the tree.
- **Git:** `worktree remove [--force --force] <realpath>` keeps git's error, then
  `worktree list --porcelain` decides whether the worktree is still registered (a list failure
  is an unknown state), within the original's 120 s and its timeout text; `branch --list` then
  `branch -D`, absent meaning already gone.
- **The rest:** the dev app profile removal with its lock check (failing closed like the
  original), the shared-profile name check, the archive reason from the linked pull request,
  the host's worktree base folder (read only; no row hands the call back), and the teardown
  warning text.
- Known differences, all failing closed or in error text only: OS error texts read in Rust's
  form; macOS `canonicalize` corrects letter case where Node's `realpathSync` does not.

Review (one round): the guard and the delete now go together and the bare deletes are private;
the recovery pass works through open folders; a pid too long to be a number counts as held;
a cut through a surrogate pair writes U+FFFD as the original does; relative paths are refused.

Tests (25): worktree removal clean, dirty with and without force, already missing, list
failure, timeout text per phase, unregistered with a read-only folder left behind; both deletes
on a top-level link; the recovery pass on a linked root and a read-only subfolder; both guards
against the root itself, `..`, siblings, links out, other projects, custom and relative bases;
folder names; branch delete; archive reason; profile sharing; the base folder; teardown
warnings; dev app profiles by id and by name with live, bad and oversized lock pids.

### 6-4e-3b-3 results

`workspaceCleanup.destroy` and `workspace.delete` in Rust, 2026-12-20, not switched on
(`procedures/workspace_cleanup/destroy.rs`, behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1` with a host
database, the bridge and the terminal layer).

- Before the archive: claim the original's delete/restore guard (`/front-door/workspace-delete`),
  wait for naming to stop, read the rows, resolve the teardown command and the worktree folder,
  and check the claim. Every hand-back to the original (an unreadable config, a config only the
  original reads, a busy workspace) happens here, before anything is written.
- From the archive on it follows the original's `runDestroy`: archive with `workspace`/`deleted`,
  git preflight, teardown, terminals, the workspace's chats (Node chats through the bridge, Rust
  chats closed by the Rust host itself), worktree removal under the root guard, branch delete,
  caches and the dev app profile. Every failure the original throws un-archives the row; the
  claim is released on every way out.
- The claim is checked, and so renewed for ten minutes, before the worktree removal, before the
  leftover folder removal and before the branch delete. A check the original answers with
  `held: false` leaves the row archived: the tombstone then belongs to the other holder or to the
  startup reconcile. That answer is a new Rust-only error, `The delete of workspace {id} stopped
  before removing its files: another delete or restore may have taken it over. Try again.`
  (INTERNAL). A lost claim before the branch delete is a warning, as the files are gone.
- An empty branch is no branch, as the original's truthy check reads it.
- Known difference: the original's git environment resolver can fail and stop the delete;
  `git_env::for_repo` in Rust cannot fail, so that step never stops a Rust delete.
- `project_deletion` (#425) keeps `run_teardown(layer, Teardown)`; destroy runs its resolved
  command through `run_teardown_command` with `TEARDOWN_TIMEOUT`.

Review (one round): keep the tombstone on a lost claim; renew the claim before each file step;
the empty branch; close only live Rust chats, as `closeScope` does.

Tests: native chats closed only in the deleted workspace, the repository-gone branch inside and
outside the root, unanswered versus lost claim checks, a worktree git cannot remove, a refused
branch delete, an empty branch; front door tests `workspace_destroy_runs_in_rust_when_switched_on`
and `workspace_destroy_closes_the_native_chats_of_the_workspace`.

### 6-4e-3c-1 results

`project.remove`, `project.purge` and the purge sweep in Rust, 2026-12-20, not switched on
(`procedures/workspace_cleanup/project_deletion.rs`, behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1`).

- `project.remove` is the original's soft delete: one transaction stamps the project's
  `deleted_at` and archives its live workspaces (reason `deleted`, the same time, so
  `project.restore` brings them back), then `workspace`/`deleted` for each and
  `project`/`deleted` go through the bridge, then each workspace's teardown (best effort, not
  on the project's checkout) and terminals stop. Worktrees stay. An unknown project answers
  `repoPath: null`; a deleted one its path, with nothing written. Every teardown config is read
  first; one the original may read differently, or a workspace added since, hands the call to
  the original before anything is written.
- `project.purge` refuses a live or unknown project with the original's text. Otherwise
  `git worktree remove` without force for each worktree (git keeps dirty ones; the repository
  folder, `local` workspaces and the repository path are never touched), then the rows and tag
  folder settings in one transaction and a `tagFolders` message. Safer than the original: a
  folder that a live project's workspace also uses is kept, and a project restored during its
  purge keeps its rows. A row write that fails after git has acted is an error, not a second run
  by the original.
- The sweep purges projects deleted more than 30 days ago, every six hours, starting after the
  original answers. Each round runs on its own task, so a panic does not end the sweep.
- The switch (6-4e-3d) must also stop the original's sweep: host-service skips its startup
  purge and its six-hourly timer when `config.frontDoor` and
  `ORGANON_NEXT_WORKSPACE_CLEANUP === "1"`, as for the terminals, and the coordinator drops the
  flag from host-service when there is no front door.

Review (one round): the live workspaces are selected again inside the write transaction;
the shared-folder rule above; the error after a git step; the sweep's panic guard; tests for a
config only the original reads and a purge with a real repository.

Tests: purge refused, purge with a clean and a dirty worktree, a shared folder, a restore during
the purge, the 30-day window; a front door test for the flag, `remove` with an unreadable
config, `remove` twice, and `purge` twice.

### 6-4e-3c-2 results

The startup reconcile of interrupted workspace deletes in Rust, 2026-12-20, not switched on
(`procedures/workspace_cleanup/reconcile.rs`, behind `ORGANON_NEXT_WORKSPACE_CLEANUP=1` with a
host database and the bridge). `FrontDoor::start_workspace_reconcile` runs it once on its own
task after the original answers, next to the purge sweep.

- As the original's `runArchivedWorkspaceReconcile`: archived rows whose project is not
  soft-deleted, with a branch; stranded when no live row uses the path and the path exists;
  skipped with a warning when the folder was made after `archived_at`, HEAD (read from disk
  through `.git` or a `gitdir:` pointer, no git process) names another branch, or a read fails.
  The live owner is checked again right before each delete, which runs the Rust destroy with
  `deleteBranch: false`, `force: false` and a best-effort teardown (`destroy::resume`).
- Differences: the path is checked again before the delete; a failed live-owner query skips that
  row instead of ending the reconcile; once the claim is held, a row that is live again (Node
  restored it) stops the resume before anything is archived (`RESUME_LIVE_AGAIN`).
- Until the switch both reconciles run at startup; the shared delete claim keeps them from
  deleting the same workspace at once. The switch (6-4e-3d) makes host-service skip
  `runArchivedWorkspaceReconcile` with `config.frontDoor` and `ORGANON_NEXT_WORKSPACE_CLEANUP === "1"`,
  as for the purge sweep.
- The same-folder check uses the folder's creation time, which macOS gives; without it every row
  would be skipped.

Review (one round): the row restored by Node between the snapshot and the claim (fixed above);
no other findings.

Tests: HEAD from a folder, a relative and an absolute pointer, detached, empty and broken
pointers; stranded selection; newer folder, other branch, unreadable folder; row selection on a
migrated temp database; a front door test with scratch repositories (clean worktree removed and
kept archived, dirty worktree kept and un-archived, a row restored during the claim left alone,
a second run does nothing).

### 6-4e-3d results

The switch, 2026-12-20: the desktop's `nextTerminalsEnv` gives the front door and host-service
`ORGANON_NEXT_WORKSPACE_CLEANUP=1` with the other next-host flags, so `next-terminals-off` turns
it off with them; the coordinator drops it when there is no front door. With the flag and a front
door, host-service skips its six-hourly project purge, the startup purge and the startup reconcile
of interrupted deletes; the Rust host runs them.

E2E on the dev app with the debug Rust host through `ORGANON_DEV_FRONT_DOOR`, a scratch home and
two scratch repositories, calls checked against `/next/stats` after each step:
- Both processes had the flag (`ps eww`).
- A clean workspace deleted from the sidebar with "Also delete local branch": worktree and branch
  gone, row archived (`deleted`), sidebar updated; the legacy `workspace.delete` too. No
  `workspaceCleanup.*` call reached the original.
- A workspace with uncommitted changes: `CONFLICT "Worktree has uncommitted changes"` without
  force, row and file kept; with force removed, branch deleted.
- `project.remove` archived all three workspaces with the project and kept the worktrees;
  `project.purge` refused a live project with the original's text, then on the deleted project
  removed the clean worktree and every row, kept the repository and the dirty worktree (git
  refuses it without force).
- An interrupted delete (row archived by hand with the app stopped, worktree left): on restart the
  front door logged `[archived-workspace-reconcile] finished 1 interrupted delete(s)`, the worktree
  went, the branch stayed; host-service logged no reconcile. Run twice.
- `next-terminals-off`: no `ORGANON_NEXT_*` flag on either process after a restart; back after
  removing it.
- #429's UI: a custom provider (added through `settings.agentConfigs.add`, since the dialog's
  Keychain save asks the owner) showed on the Providers page, was renamed with the pencil (list and
  database updated), and showed under its new name in a chat's provider picker. No chat started.

Seen: without its own `app/.env` the dev app's local API takes the installed app's port 4890 and
fails with `EADDRINUSE`; the E2E used a temporary `.env` with its own ports. Not checked: the
six-hourly timer and the 30-day window (time), a Keychain save through the dialog, the dirty delete
through the dialog.

### 6-4e-6a results

The restore claim through the front-door bridge, 2026-12-23. `/front-door/workspace-delete`'s
claim now takes a kind, `delete` (the default, so older callers keep working) or `restore`. A
restore claim is held like host-service's own restore, so its deletes and restores refuse while
the Rust host restores; check and release work as for a destroy. `Bridge::claim_restore` sends
it. Nothing calls it until 6-4e-6c.

### 6-4e-6b results

host-service's `gitRestoreWorktreeTask` in Rust, 2026-12-24, with no caller yet: prune, then the
branch registered at the path or elsewhere, a taken folder, the branch resolved locally or
fetched from its remote (15 seconds, git's "couldn't find remote ref" read as a missing branch,
any other failure as fetch-failed), then the worktree added on the existing branch with
`push.autoSetupRemote`, a failing post-checkout hook tolerated as Node's `hookTolerance` does. A
remote other than `origin`, which the port's ref resolution does not name, goes to Node before
any git write. Tests run on scratch repositories with a local bare origin.

### 6-4e-6c results

`workspaces.restore` in Rust behind `ORGANON_NEXT_WORKSPACE_RESTORE=1`, 2026-12-24, off. Under
Node's restore guard (6-4e-6a), a local workspace is made live again, and a worktree is checked
out again on its branch (6-4e-6b); then the row is unarchived and announced as created, and a new
checkout gets its setup terminal. Refusals answer as Node's do, word for word, with `userError`'s
`i18nKey` and `i18nParams` for a missing branch and an unreachable remote (`trpc::user_error`;
`BAD_GATEWAY` added to the code table). A project not set up here, a setup config only Node runs,
or another remote goes back to Node before anything is written, with the guard released.

From the QA review, fixed before shipping: once Rust has checked a worktree out, a failed
unarchive write answers an internal error instead of handing back (Node would find the worktree
registered and skip the setup terminal), and a restore guard Node cannot be asked about answers an
internal error, not "already being restored or deleted". `front_door.rs`
`workspace_restore_runs_in_rust_when_switched_on` covers a branch checked out elsewhere, an
already registered worktree (no setup terminal), both failures, and the setup terminal's launch
in the new worktree through a fake pty daemon (python3, under a temporary folder; it exits with
the test binary). The test host's git skips the owner's config (`ORGANON_TEST_GIT_ISOLATED=1`,
read in debug builds only). Checks after the rebase onto main: fmt, clippy, `--lib workspace_`
105 passed / 1 ignored, `--test front_door workspace_` 5 passed. Open: an internal error's message
names the bridge route, which Node never shows.

### 6-4e-6d results

Workspace restore switched on with the other next flags, 2026-12-24: the desktop's
`nextTerminalsEnv` adds `ORGANON_NEXT_WORKSPACE_RESTORE=1`, and the coordinator deletes an
inherited value, so `next-terminals-off` turns it off with the rest.

Dev-app E2E (2026-12-23, independent tester; throwaway home, a scratch repository whose origin is
a local bare repository, so no network, no agent and no quota; workspaces archived with
`workspaceCleanup.destroy` and restored from the Workspaces page's Restore item, most cases also
by the raw tRPC call; routing read from host-service's own request log, where Node saw only the
preflight `OPTIONS` for `workspaces.restore`, and from the error shape, Node's dev errors carrying
a `stack`):

| # | Case | Result |
|---|---|---|
| 1 | local workspace: back in the sidebar, the repository's HEAD, status and branches unchanged | pass |
| 2 | worktree whose branch is still local: checked out again at its own commit, opens | pass |
| 3 | branch only on origin: fetched, checked out, tracking the remote branch | pass |
| 4 | branch on neither: NOT_FOUND with `restoreBranchMissing` and its params, stays archived | pass |
| 5 | folder already at the worktree path: CONFLICT, folder untouched, stays archived | pass |
| 6 | branch open in another live workspace: CONFLICT naming it, stays archived | pass |
| 7 | restore during a delete (12-second teardown): CONFLICT "already being restored or deleted" from the UI and the raw call; the delete then finished | pass |
| 8 | setup config: the setup command ran in the new worktree, a terminal session made at restore | pass |
| 9 | unreachable origin (a missing local path): BAD_GATEWAY with `restoreFetchFailed`, stays archived | pass |
| 10 | `next-terminals-off`: no next flags; Node answered cases 1-7 and 9 with the same codes, messages, i18n keys and git results; flags back after the file was removed | pass |

Notes: the restored setup terminal has no "Workspace Setup" title and no pane is opened for it,
the same as Node. The QA fixes of 6-4e-6c landed after this run; their cases are covered by the
`front_door` test.

Installed 2026-12-24 01:17 (PR 466 build, merge `6e83444c`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and
`ORGANON_NEXT_WORKSPACE_RESTORE=1` on host-service beside the earlier next flags. Not exercised in
the installed app: a restore from the UI. Rollback: the PR 461 bundle is kept in `install-466`.

### 6-4e-5a results

Node's event broadcasts relayed through a Rust queue, 2026-12-22, not switched on (behind
`ORGANON_NEXT_EVENTS=1` on both sides; Node only with `config.frontDoor`).

- Node: under the flag `EventBus.broadcast` hands each message to `createRustEvents`
  (`events/rust-events.ts`), which posts ordered batches (≤ 256 events and ≤ 1 MB; a larger event
  alone) to `POST /next/events` with the host secret, one request in flight, 5 s timeout, one
  retry, then a log line. Each process has a random epoch and each batch a sequence number; a
  retry repeats it. In-process listeners and the per-client `fs:events`/`error` sends are
  unchanged.
- Rust: `/next/events` in both routers (401 before 404 when off; 400 for a body that is not
  `{epoch, seq, events: [...]}`; 8 MiB limit) drops a batch whose seq is not newer for its epoch,
  so a timed-out retry is not sent twice, and sends the rest in order on a broadcast channel of
  4096. Each `/events` client subscribes before its upstream Node socket opens and gets both
  streams; a client 4096 behind gets Close 1013, and an upstream close closes the client.
- Differences: broadcasts and a client's own `fs:events` no longer share one ordered socket (no
  consumer depends on it); a slow client is closed instead of buffered without limit; events Node
  posts while Rust's flag is off are dropped, so both flags go on together (the desktop sets them
  together).

Review (one round): duplicate on a timed-out retry (sequence numbers), the body limit (byte cap
and 8 MiB), a panic on a body that is not an object, a broadcast missed while connecting.

Tests: Node 11 (no socket broadcast under the flag, order, one in flight, retry with the same seq,
byte split); Rust `event_bus` 7 (off, auth, fan-out to two clients in order, a client's fs frame,
upstream close, slow client, duplicate batches, bad bodies, a 3 MB burst, an event posted during
the upgrade) and the WebSocket proxy tests in `front_door`.

### 6-3a results

`usage.logins` and `usage.sessionAccount` answered in Rust, 2026-12-22, not switched on (behind
`ORGANON_NEXT_USAGE=1`). Module `procedures/usage.rs` ports `profiles.ts` (Claude profile and
Codex home discovery), the Claude fingerprint and email reads from `claude.ts`,
`session-account.ts` and `resolveAmbientCodexHome`. Each lookup arm runs under a 5 s timeout.

- The Keychain is read the way Node reads it: `/usr/bin/security` with the same arguments, stdout
  and stderr each capped at 1 MiB while reading (past that the call fails and the child is
  killed), 5 s timeout. `ORGANON_SECURITY_BIN` (a fake for tests) is honoured only in debug builds.
- Inputs Rust does not handle the way Node does go to the original: a relative `CODEX_HOME` or
  injected Codex home, and a HOME that is relative, not normalized or ends in a slash.
- Folder names come from path prefixes, not byte offsets, so non-ASCII homes and profile names
  work.

Review (one round): the uncapped `security` pipe, relative paths reaching `canonicalize`, HOME
with a trailing slash, the test-only binary override in release builds; all fixed.

Tests: `--lib usage` 10 (including the cap test: 1 MiB exact, endless stdout and stderr, non-zero
exit, arguments; and relative Codex homes), `--test front_door usage` 3 (one sends a relative
`CODEX_HOME` to the original), `event_bus` 7 after the rebase onto #432. All run on scratch
homes with a fake `security`; none touch the real `~/.claude`, `~/.codex`, `~/.organon` or the
Keychain.

### 6-4e-4a results

Workspace create's pure parts ported to Rust, 2026-12-22, with no caller yet (6-4e-4b is the
first). Module `procedures/workspace_create.rs`: branch name sanitizing and dedupe (host-service's
`sanitize-branch.ts`), prompt slugs, PR local branch names, friendly names (the friendly-words
1.3.1 lists, copied unchanged with their MIT notice in `app/THIRD_PARTY_NOTICES.md`), the branch
prefix (`resolveBranchPrefix`), the worktrees folder and `safeResolveWorktreePath`. In
`config.rs`: `initial_command` (`resolveInitialCommand`) and `chain_phases` (`chainPhases`);
teardown now uses the same `chain_phases`, with the same output.

- Inputs Rust does not handle like Node return `Err`/`None` so the caller can hand the call back:
  an invalid project config (Node runs a `printf … && false` command), relative paths.
- Differences: a dedupe cut inside an emoji drops the pair (Node keeps half, which git sees as
  U+FFFD); words picked with std's random keys instead of `Math.random`. The 4b caller reads git's
  `user.name`, the `gh` login and the `host_settings` prefix columns.
- `safe_resolve_worktree_path` is lexical only, as in Node; it is not a containment check
  against symlinks.

Review (one round): the missing MIT notice (fixed); the cut emoji, the lexical path check and the
`dead_code` allows are left to 6-4e-4b.

Tests: `--lib workspace_create` 11, with 205 input and output pairs recorded from the TypeScript
originals; the reviewer re-ran them against the TypeScript and added 73 more cases, all equal.
`--lib workspace_cleanup` 38 and `--lib procedures::config` 2 (teardown unchanged).

### 6-3c results

The usage writes Rust can do without Node's quota cache, 2026-12-22, not switched on (behind
`ORGANON_NEXT_USAGE=1`).

- `usage.setDefaultAccount` with `selection: null`: the same `host_settings` upsert as Node, then
  the default-account pointer written as `syncDefaultAccountPointer` writes it (`state/` created,
  real path followed, a dangling or looping link replaced by a file, temp file and rename). If the
  pointer cannot be written after the DB write, the call goes to Node, which repeats both
  (the upsert is idempotent) and answers with its own error.
- `usage.prepareAccount` of a folder that is not a discovered profile: `BAD_REQUEST` "No {agent}
  profile found at {selection}." with nothing written. Node's discovery stops after 1.5 s, so its
  list is never larger than Rust's, and a Rust refusal is always a Node refusal.
- To Node before any write: `setDefaultAccount` and `prepareAccount` of a profile (Node checks it
  against its quota cache, then shares session state and provisions), every `removeAccount`
  (Node drops its quota cache after it), and input zod would refuse. Moved to 6-3c-2.
- A Claude state file (`.claude.json`, `.credentials.json`, the default `~/.claude.json`) that
  exists but serde_json does not parse (a lone surrogate escape, nesting past 128, a number past
  f64) sends the whole call to Node, for `logins`, `sessionAccount` and `prepareAccount`. Before
  this, 6-3a would have left such a profile out of `logins`.

Review (one round): the serde_json gap (fixed as above), an untested hand-back after the DB write,
`ORGANON_HOME_DIR` untested, the `write_db` doc, credentials read for a membership check,
`removeAccount` missing from `is_mutation`; all fixed.

Tests: `--lib usage` 12 (the pointer cases Node's `syncDefaultAccountPointer` was run on, the
parse gap); `--test front_door usage` 5: flag off; every hand-back with the scratch tree
byte-identical, the DB row unchanged and `security` never run; the four refusals; the null
switch for Claude and Codex; a `state` path that is a file; a lone surrogate in a profile.

### 6-4e-5b results

Rust-origin events published straight to the Rust queue, 2026-12-22, not switched on (behind
`ORGANON_NEXT_EVENTS=1`).

- Rust: with the flag on, the bridge is attached to `FrontDoor.events`. `Bridge::send` builds the
  client event for each message and publishes it in send order before it posts the batch to
  Node, so a retry never publishes twice; the batch then carries `"published": true`. Kinds:
  `git:changed` (`paths` only when present), `agent:lifecycle`, `agent:bindings-changed`,
  `terminal:lifecycle` (exit, resumed), `port:changed` (with the label read as Node reads it:
  the workspace's `worktree_path`, then `ports.json`; an empty path gives no label) and
  `chat:sessions-changed` (only when the listing changed). Key order follows Node's zod schemas.
- Node keeps every bridge message, because it needs them itself (git status store, pull-request
  runtime, page watch, activity, naming, task start), and with `published` skips only the socket
  copy: new `EventBus.withoutBroadcast(type, apply)`, synchronous, so nothing else of that type is
  dropped. Events Node derives from these (fanOut's `workspace:changed`, chat bindings) still
  come from Node.
- Flag off: the bridge body is byte-identical and Node broadcasts as before.
- Differences: Rust publishes before Node accepts the batch, so with Node down or refusing it,
  clients still get the event; an `agent:lifecycle` chime can then fire while Node never runs its
  activity touch, naming or task start. `occurredAt` for port and chat events is Rust's clock.
  Rust's port label cache re-reads on the `ports.json` signature but does not get Node's
  `invalidateLabelCache`.

Review (one round): test messages in a shape Node's schema refuses (`signal: null`), no
cross-language byte check, the label path untested, an empty worktree path; all fixed.

Tests: one shared fixture (`tests/fixtures/client_events.json`) of bridge messages and expected
events, checked by both sides: Rust `event_bus` (each kind once with the exact bytes, flag off)
and Node (`bodySchema` parse, a real `EventBus`, relayed bytes equal the fixture); the label
cases in `terminal_layer`; Node `front-door-bridge.test.ts` and `event-bus.test.ts` 41 pass.

### 6-4e-5c results

Project, workspace and tag folder events built by Rust, 2026-12-22, not switched on (behind
`ORGANON_NEXT_EVENTS=1`).

- With the flag on the bridge also knows the DB path. For a batch with project, workspace or
  tag folder messages, Rust builds every event in one read-only DB read (new
  `procedures/snapshots.rs`, reusing the project, workspace and tag folder readers) and publishes
  them as in 6-4e-5b. All or nothing per batch: with no DB, a failed read or a workspace tag
  outside ASCII (Rust does not copy JS lower-casing for it), Rust publishes nothing and Node
  broadcasts the whole batch as before.
- Events: `project:changed` (no `tagSettings`, as Node's bridge path; `project: null` on
  delete), `workspace:changed` (Node's snapshot keys, normalized and sorted tags; `workspace:
  null` on delete, nothing while the row is still live), `tag-folders:changed` (the scope as the
  user sees it).
- Node wraps `emitProjectChanged`, `emitWorkspaceChanged`, `emitLocalWorkspaceDeleted` and
  `broadcastTagFolderScope` in `withoutBroadcast`; its listeners (the pull-request runtime,
  naming cancellation, `missing`) still run. The audit of every mutation Rust answers found no
  event missing or doubled. Still from Node: what only Node produces (the activity touch,
  naming jobs, `workspaces.create` and `workspace:create-settled` until 6-4e-4, tag setting
  procedures, the base-ref fetch `git:changed`, page watch).
- Differences: Rust reads the rows just before Node does, so a write between the two reads can
  make them differ for a moment (clients replace the whole snapshot); if every bridge post fails,
  clients have the event but Node's listeners did not run; tag folders sort with ICU root
  collation where Node uses the process locale (same for ASCII; already so in `tagFolders.get`).

Review (one round): nothing to fix; the differences above are recorded.

Tests: shared fixture `tests/fixtures/snapshot_events.json` (rows, messages, events) checked by
Rust `event_bus` 11 and by Node through `bodySchema` and a real `EventBus`; `--lib` tag folders,
project settings, workspace and bridge 79; `--test front_door` project, tag and workspace 6;
bun `front-door-bridge.test.ts` + `event-bus.test.ts` 42 (run by the developer before the
rebase).

### 6-3b results

The usage quota readers ported to Rust, 2026-12-22, with no lookup arm yet (6-3e wires them).
Module `procedures/usage/quota.rs`.

- Readers for Claude, Codex, Grok, Antigravity (macOS only, its Keychain item read with
  `/usr/bin/security`) and OpenCode, with Node's read gates (a refused read, 429 or 5xx, waits 5
  minutes doubling to 1 hour), the five-minute cache with force refresh, the 30 s re-read of a
  lapsed Antigravity login, and the Antigravity last-good file (`agy-quota.json`, atomic write,
  validated on load; it holds windows, time and an account id, no token).
- Every case Rust does not model returns `Unsupported` before any token is sent, so the call goes
  to Node and only one host polls.
- Test base URLs (D-112): `ORGANON_CLAUDE_API_URL`, `ORGANON_CODEX_API_URL`,
  `ORGANON_GROK_API_URL`, `ORGANON_AGY_API_URLS` (comma list, daily host first); OpenCode uses the
  Claude and Codex ones. Read only in debug builds; a release build always calls the real hosts.
- Requests copy undici's default headers and ignore proxy variables, as Node's `fetch` does.
  No new dependency (`reqwest` was already used).
- Differences: network error texts are Node's two fixed strings; a few JSON error texts only
  resemble V8's; the last-good file is written before answering (Node writes it in the
  background).

Review (one round): nothing blocking; tokens are not logged or returned, and Unsupported is always
decided before a request. Moved to 6-3e: separate Rust and Node caches and read gates once some
calls fall back to Node; a failed client build.

Tests: `--lib procedures::usage` 20 (9 new: every provider against the shared fixture
`tests/usage_quota.json` with key order, headers, cache hit, force refresh and refusal backoff;
unmodelled cases call no provider; Antigravity lapsed and stale readings; Grok protobuf; Codex
windows; JS number and date reading). The developer ran Node's own readers on the same fixture
under Node 22: same output. Fake servers on 127.0.0.1, scratch homes and a fake `security` only.

### 6-4e-4b results

Workspace create's git and disk steps in Rust, 2026-12-22, with no caller yet (6-4e-4d is the
first). Module `procedures/workspace_create/worktree.rs`; git runs through the existing
`git_write::run` with the project's git environment (`GIT_TERMINAL_PROMPT=0`, askpass set).

- Prune, ref resolution (local, remote-tracking, tag, HEAD), start points, the new-branch base
  upgraded to its upstream and fetched (`fetch --quiet --no-tags -- <remote> <branch>`, 30 s,
  a failure only logged), branch planning (a tag refused with Node's message), branch and
  worktree lists, `worktree add` plain or sparse (removed again if the sparse checkout fails,
  post-checkout hook failures tolerated as in Node), `push.autoSetupRemote`, `branch.X.base`,
  and `shareClaudeContext` (ignored Claude files copied with their mode and never over an
  existing file, the agent memory folder linked inside the repo).
- Rollback removes only what this create added: the path must still resolve to the folder
  recorded right after the add, with the same device and inode, and git must still list it.
- Hand-backs before any write: a path that already exists (also an empty folder, which Node
  would use), a start point starting with `-`.
- Differences: concurrent fetches of the same base are not merged; extended attributes are not
  copied; the fetch timeout kills git but not an ssh child.
- A cut inside an emoji in branch dedupe now gives U+FFFD, which is what git gets from Node.

Review (one round): rollback refusal untested, path-only identity, option injection through refs
starting with `-` (shared with Node), the copy's brief default mode; all fixed.

Tests: `--lib workspace_create` 23 (git steps replayed from the TypeScript originals on rebuilt
scratch repos with a bare remote: ref resolution, start points, fetch, 12 worktree add cases,
the worktree map, `shareClaudeContext`; rollback refusals for a swapped link, an unlisted
worktree and a re-made folder), `--lib workspace_cleanup` 38, `--lib procedures::project` 30.
No network, no real repository.

### 6-4e-4c results

The bridge actions workspace create needs after the git step, 2026-12-22, with no caller yet
(6-4e-4d is the first).

- Rust does itself: the DB row and tags, `push.autoSetupRemote`, `branch.X.base`,
  `shareClaudeContext` (6-4e-4b), the setup and command terminals, the rollback. No git watcher
  registration is needed: Rust watches what clients ask for.
- Rust asks Node, because Node owns the state:
  - the `workspace:changed` "created" event: the existing workspace bridge message;
  - `startNaming` on `/front-door/bridge` (`{workspaceId, prompt, branch, agent}`): Node's naming
    state and first job; recorded as done only after the job was scheduled, so a retry still
    schedules;
  - `createSettled` on `/front-door/bridge`: `workspace:create-settled`, sent once per
    `workspaceId:occurredAt`;
  - `launchAgents` on the new `POST /front-door/workspace-create` (host secret, 1 MiB, at most 20
    launches): Node's `dispatchSugarAgents`, so chats start in Node's chat runtime; one launch per
    `workspaceId:launchId` (the last 100 kept), a retry waits for the first. Rust's
    `Bridge::launch_agents` has a 60 s timeout.
- Not in these actions: `validateAgentLaunchOptions` (6-4e-4d runs it before the git step);
  `task.start` (creates with a `taskId` stay with Node).
- Differences: the "already done" sets are in memory, so a retry after a host-service restart
  can name again (Node's own naming state is in memory too).

Review (one round): naming recorded before it was scheduled (fixed); the launch validation, the
retry after a launch timeout, and never sending an empty prompt or a long branch are rules for
6-4e-4d.

Tests: bun `front-door-bridge.test.ts` 32 (naming once and after a cleared state, archived and
missing rows, settled once and again for a new time, the new route's 401, 400 and 503, one launch
per launch id); Rust `--lib bridge` 19 (the new messages and `launch_agents` against a fake Node).

### 6-4e-5d results

The event bus switched on with the other next flags, 2026-12-23: the desktop's
`nextTerminalsEnv` adds `ORGANON_NEXT_EVENTS=1`, and the coordinator deletes it when there is no
front door. Both sides read the same environment object, so Node relays and Rust publishes
together; `next-terminals-off` or `next-front-door-off` turns the flag off with the rest at the
next host start. A client closed with 1013 ("Events fell behind") reconnects like any other close,
sends its `fs:watch`, `fs:watch-file` and `git:watch` again, and refetches.

Dev-app E2E (2026-12-22/23; own `.env`, throwaway home, scratch repository, CDP frame capture
and a capture of Node's `/next/events` posts):

| # | Check | Result |
|---|---|---|
| 1 | `ORGANON_NEXT_EVENTS=1` in host-service and the Rust host; Node posts one batch per relayed frame; Rust-origin events need no post | pass |
| 2 | `git:changed` once on edit and on commit; Changes pane and git queries refresh | pass |
| 3 | `terminal:lifecycle` exit once | pass |
| 4 | `port:changed` add with its `ports.json` label, remove after kill, once each | pass |
| 5 | `agent:lifecycle` (stand-in CLI, no quota) and bindings once each | pass |
| 6 | `chat:sessions-changed` on create and close, same counts as Node alone; rename is pane-local in Node too | pass |
| 7 | project, workspace and tag folder snapshots once per mutation; sidebar correct | pass |
| 8 | `fs:events` still from Node's socket; single-file watch | pass |
| 9 | front door killed: client reconnects in about 4.5 s, resends watches, refetches git status and diff | pass |
| 10 | `next-terminals-off` (in the dev home): no next flags, no posts, events once via Node; removed: flag back | pass |
| 11 | host-service alone (dev app without a front door; the off file itself works only in a packaged app) | pass |

No frame was delivered twice in any run. Side findings, not from this step: an agent resume
started the real `claude` in the dev app after a front-door restart and after `exit` in the
agent's shell (stopped at its onboarding screen, no prompt, no quota); the Changes pane showed
"Commits 0" for a branch one commit ahead.

Installed 2026-12-23 01:15 (PR 443 build, merge `02d5f588`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and
`ORGANON_NEXT_EVENTS=1` on host-service beside the earlier next flags. Not exercised in the
installed app: the UI after install (the event bus was checked in the dev app only). Rollback:
the PR 428 bundle is kept in `install-443`.

### 6-3c-2a results

`usage.removeAccount` in Rust behind `ORGANON_NEXT_USAGE=1`, 2026-12-24, off. The host's quota
cache is now one per `Ctx`, made at its first use. As Node does, the profile is checked against
it (an unknown one gets Node's BAD_REQUEST), then the folder is deleted and, for Claude on macOS,
every spelling's Keychain item (through `security`, no timeout, as Node's `execFile` sets none),
the default pointer is cleared when it named the profile, and the cache is dropped. Everything
that could make Node answer differently is checked before the first delete and handed back: a
protected or outside-home folder, a quota read the port does not model, a pointer file that
cannot be read, and a legacy settings row Node would migrate first. A failed delete or pointer
write after that also goes to Node, which repeats the idempotent steps. Tests use scratch homes
and a fake `security`; `front_door.rs` covers a default Codex home listed as a profile, which is
handed back. QA review: no blocking findings.

### 6-3c-2b results

host-service's `session-share.ts` in Rust (`procedures/usage/session_share.rs`), 2026-12-24, no
caller yet: a secondary profile's session folders and prompt history are linked to its provider's
default home, merged first, with conflicts left in the pending folder and the history drained from
its offsets in generation order. A relative path is refused before anything is touched, so the
caller can hand the call back; the caller (6-3c-2c-2) also hands back a session name that is not
UTF-8. `tests/fixtures/session_share.ts`
runs Node's own `session-share.ts` on twelve scratch trees and records each tree before and after;
the Rust test builds each "before" tree and must reach the same "after", links, file modes and
contents included. QA review: no blocking findings.

### 6-3c-2c-1 results

agent-setup's profile provisioning in Rust (`procedures/usage/provision.rs`), 2026-12-24, not
wired yet: `provider-profiles.ts` and `profile-sharing.ts` (shared folders and files, the ledger
written as `{version, sharedFrom, files, keys}` with no trailing newline, the JSON key merge with
JavaScript's number formatting and key order), `writeFileIfChanged` (through a symlink to its
target, a `.<pid>.tmp` and a rename, mode 0644), and the managed hooks merge, byte for byte with
the original. `check()` refuses, before any write, what the port does not do alike: the bundled
plugin for a profile with its own `skills/`, unparsable or non-UTF-8 files, hook shapes and
prototype names JavaScript treats differently. Fixtures are recorded from agent-setup's own code
(`tests/fixtures/provision.ts`, run with bun on scratch homes): integer-like keys, `-0`, `1e21`,
large numbers, control characters and U+2028, stale hooks, ledger drift and user-owned surfaces.
QA review: no blocking findings; nits left open: a symlink to a non-UTF-8 target is treated as
dangling (APFS names are UTF-8), letter-case aliases resolve through `canonicalize`, and Node's
"[agent-setup] Updated/Verified" log line is not printed.

### 6-3c-2c-2 results

`usage.setDefaultAccount` and `usage.prepareAccount` of a profile in Rust behind
`ORGANON_NEXT_USAGE=1`, 2026-12-24, off. `setDefaultAccount` checks the profile against the Rust
quota cache (the read-only check first), then writes the row and the pointer and provisions the
profile: session share (6-3c-2b), then agent-setup's provisioning (6-3c-2c-1). A provisioning
error is logged and the switch kept, as Node's catch does. `prepareAccount` provisions a
discovered profile and hands a failed step back to Node. Error texts are Node's own ("No {agent}
login found at {selection} — refresh usage and pick again.", "No {agent} profile found at
{selection}."), and the Codex default home mirrors `resolveAmbientCodexHome` for both share and
provisioning. What the port does not provision alike, including a session-share name that is not
UTF-8, goes to Node before anything is written. Writes stay inside the profile and, for the
session share, the provider's default home, as Node's do. QA review: no blocking findings.

### 6-3e-b results

Boot provisioning in Rust behind `ORGANON_NEXT_USAGE=1`, 2026-12-24, off. Once Node answers
health (so its migrations have run), the Rust host runs `provisionSelectedAccounts` once: a legacy
`host_settings` column with no pointer file is linked into one (a hard link, EEXIST ignored, an
empty pointer meaning the system login), then each selected Claude and Codex profile that still
exists gets the session share and agent-setup's provisioning; a per-account error is logged and
the run goes on. host-service skips its own boot run under the same condition
(`config.frontDoor && ORGANON_NEXT_USAGE === "1"`), as it does for the workspace cleanup. A
profile the port refuses (for example one with its own `skills/`) is handed to a new bridge route,
`POST /front-door/provision-account` (`{agent, dir}`, behind the host secret), which runs
`provisionClaudeAccount` or `provisionCodexAccount` exactly as Node's boot does, without the
discovery check `usage.prepareAccount` makes; a failed hand-off is logged and the next account
still runs.

Reviews: QA found the refused-profile gap (neither host provisioned it), fixed by the hand-off;
Dev A's review of the hand-off found that `prepareAccount` refuses undiscovered profiles, fixed
by the bridge route. Tests: Rust covers a refused Claude profile and a refused Codex home with the
first hand-off failing; the bun test covers the route's secret, input checks, pass-through and
error shape. Open: boot provisioning may now overlap Node's `shareClaudeContextForWorktrees` at
host start; that writes worktree context while provisioning writes profile links, believed to be
separate paths (unverified).

### 6-5f results

The last host reads switched on with the other next flags, 2026-12-25: the desktop's
`nextTerminalsEnv` adds `ORGANON_NEXT_HOST_REST=1`, and the coordinator deletes an inherited value,
so `next-terminals-off` turns it off with the rest. Node reads no such flag; only the Rust host
does.

The desktop always sets `ORGANON_AUTH_CONFIG_PATH`, but its host-service entry mints from
`auth-token.enc`, read fresh on every mint, so a re-login needs no restart. 6-5g
([#513](https://github.com/viko-nexus/organon/pull/513)) reads that file in Rust as well, so
`host.info`, `host.apiToken` and the owner check of `system.update` are answered here too; a token
file the original would move aside is still its to answer.

Dev-app E2E (2026-12-25, independent tester, a dev app on its own ports and throwaway home, fake
`claude`, `codex` and `security` first on the login `PATH`, the owner's layout: agent position
Right, a plain-folder workspace with Files open and a git workspace). No real agent turn and no
quota spent; the owner's `~/.organon`, auth file and Keychain untouched.

| # | Check | Result |
|---|---|---|
| 1 | `/next/stats` after two minutes of use: rustCalls 626, originalCalls 3, probeCalls 2 (fallback 0.5%) | pass |
| 2 | `sessions.installedAgents` answered by Rust, the same as Node | pass |
| 3 | `host.info` in Rust, as a batch call and as the tray's plain GET | pass |
| 4 | `system.updateStatus` in Rust: idle, not updatable | pass |
| 5 | `git.getStatus` on the plain folder: Node's PRECONDITION_FAILED, no toast; the git workspace's Changes unchanged | pass |
| 6 | `listMcpServers` the same with the flag on and off | pass |
| 7 | `promptSuggestions.next` reaches Rust (a preset with no binary answers `{suggestion:null}`) | pass, without a real turn |
| 8 | `organon auth whoami` in a dev-app terminal: `host.apiToken` in Rust | pass |
| 9 | re-login without a restart | not run: a dev app signs in locally only at start, and sign-out stops the hosts |
| 10 | `next-terminals-off`: the same calls go to Node with the same answers; back in Rust once removed | pass |

Calls still on Node in that run, outside 6-5: `workspaceCreation.searchBranches`,
`workspaceCreation.searchPullRequests` and, at boot, `settings.agentConfigs.list` (planned as
6-5h). Evidence: `~/.organon/e2e-ui-followup-evidence/host-rest-6-5f-2026-12-25/` (local).

Installed 2026-12-25 03:00 as install-512 (main
[`c58cc1d868`](https://github.com/viko-nexus/organon/commit/c58cc1d8680d12f3bbc8993dcad1ea5e2ccd269e)):
signature, bundle hashes, local API, chat read and profile migration pass, and host-service runs
with `ORGANON_NEXT_HOST_REST=1`. Shortly after the restart the installed front door showed
rustCalls 123, originalCalls 1 (`sessions.closedMidTurn`), probeCalls 2.

### 6-5h and 7-2 switch results

The branch searches and the agent-config seed (6-5h,
[#515](https://github.com/viko-nexus/organon/pull/515)) and a Rust chat's pane tab and
terminal-ending close (7-2, [#518](https://github.com/viko-nexus/organon/pull/518)) switch on with
the other next flags in [#519](https://github.com/viko-nexus/organon/pull/519): the desktop's
`nextTerminalsEnv` adds `ORGANON_NEXT_HOST_REST_2=1` and `ORGANON_NEXT_PANES_CHAT=1`, and the
coordinator deletes inherited values, so `next-terminals-off` turns them off with the rest. Only
the Rust host reads either flag.

Dev-app E2E (2026-12-25, independent tester, fake agents and a throwaway home, no quota): 8/8 PASS.
Branch search with one fetch per project per 30 s and quiet failures; the PR-search refusals in
Node's wording; 23 agent-config rows with no duplicates after two restarts; `panes.newTab` and
`panes.close` on Rust chats answered in Rust, the other Rust chat left running; a Node
(Antigravity-like) chat still Node's; `next-terminals-off` round trip. After a restart, stats
showed originalCalls 1 (`sessions.closedMidTurn`).

Installed 2026-12-25 10:19 as install-519 (main `b39463cd35`): signature, bundle hashes, local
API, chat read and profile migration pass; host-service runs with `ORGANON_NEXT_HOST_REST=1`,
`ORGANON_NEXT_HOST_REST_2=1` and `ORGANON_NEXT_PANES_CHAT=1`. Shortly after the restart the
installed front door showed rustCalls 141, originalCalls 1 (`sessions.closedMidTurn`),
probeCalls 2. Installed UI not exercised.

### Switch 3 results

`/events` served without host-service (7-7a, [#530](https://github.com/viko-nexus/organon/pull/530)), a new workspace's pull request
sync from Rust's own event queue (7-7c, [#542](https://github.com/viko-nexus/organon/pull/542)), the attachment sweep (7-14,
[#533](https://github.com/viko-nexus/organon/pull/533)) and a create's first agents (7-13, [#538](https://github.com/viko-nexus/organon/pull/538)) and first chats (7-13b,
[#546](https://github.com/viko-nexus/organon/pull/546)), the workspace delete and restore guard (7-12, [#535](https://github.com/viko-nexus/organon/pull/535)) and the
workspace activity stamp (7-11a, [#545](https://github.com/viko-nexus/organon/pull/545)) and a Rust chat's binding and ports written
in Rust (7-11b, [#549](https://github.com/viko-nexus/organon/pull/549)) switch on with the other next flags: the
desktop's `nextTerminalsEnv` adds `ORGANON_NEXT_EVENTS_DIRECT=1`, `ORGANON_NEXT_PR_CREATED=1`,
`ORGANON_NEXT_ATTACHMENT_SWEEP=1`, `ORGANON_NEXT_FIRST_AGENTS=1`, `ORGANON_NEXT_DESTROY_LOCK=1`,
`ORGANON_NEXT_ACTIVITY=1` and `ORGANON_NEXT_CHAT_BINDINGS=1`, and the coordinator deletes inherited values, so
`next-terminals-off` turns them off with the rest. host-service also reads
`ORGANON_NEXT_PR_CREATED` ([app.ts L232](https://github.com/viko-nexus/organon/blob/2ca2fb3544/app/packages/host-service/src/app.ts#L232)),
`ORGANON_NEXT_DESTROY_LOCK` ([app.ts L366](https://github.com/viko-nexus/organon/blob/2ca2fb3544/app/packages/host-service/src/app.ts#L366)),
`ORGANON_NEXT_ATTACHMENT_SWEEP` ([app.ts L385](https://github.com/viko-nexus/organon/blob/2ca2fb3544/app/packages/host-service/src/app.ts#L385)),
`ORGANON_NEXT_ACTIVITY` ([app.ts L496](https://github.com/viko-nexus/organon/blob/2ca2fb3544/app/packages/host-service/src/app.ts#L496)) and
`ORGANON_NEXT_CHAT_BINDINGS` ([app.ts L501](https://github.com/viko-nexus/organon/blob/2ca2fb3544/app/packages/host-service/src/app.ts#L501), only with `ORGANON_NEXT_TERMINALS`),
to leave that work to Rust. It gets the same values: `nextTerminalsEnv` goes into host-service's
env, and the front door's env is a copy of it.

Dev-app E2E, 2026-12-25 on the PR head `20ca99b091`: 7 of 8 lines PASS. `/events` is served with no
upstream socket and reconnects after a front-door restart; the PR runtime syncs a new workspace with
no call from host-service; the sweep removes only the 31-day fixture; deletes and restores claim the
guard in Rust (a second delete and a restore during a delete get `CONFLICT`); activity is stamped
once per 30 s from Rust; a Rust chat's binding, ports and queue are in Rust's layer, also after a
Node chat on its terminal stops; `next-terminals-off` round trip. Line 4 (first agents) passes for a
CLI-shaped create only: a create from the UI still goes to Node (F1 in
[phase 13](../plan/phase-13-rust-host-cleanup.md)). Evidence on the laptop:
`~/.organon/e2e-ui-followup-evidence/switch-3-2026-12-25/` (not in the repo). Merged as
[b6c89ad120](https://github.com/viko-nexus/organon/commit/b6c89ad120) and installed as install-554
(2026-12-25 14:03 WITA).

### 7-3 to 7-6 and 7-15 switch results

Chats created without host-service (7-3, [#521](https://github.com/viko-nexus/organon/pull/521)),
the eight-chat cap's eviction of the oldest unwatched chat (7-4,
[#522](https://github.com/viko-nexus/organon/pull/522)), chats started side by side (7-5,
[#520](https://github.com/viko-nexus/organon/pull/520)) and the browser calls and CDP relay (7-6,
[#523](https://github.com/viko-nexus/organon/pull/523),
[#524](https://github.com/viko-nexus/organon/pull/524)) and the auth-token quarantine (7-15,
[#529](https://github.com/viko-nexus/organon/pull/529)) switch on with the other next flags in
[#526](https://github.com/viko-nexus/organon/pull/526): the desktop's `nextTerminalsEnv` adds
`ORGANON_NEXT_CHAT_DIRECT=1`, `ORGANON_NEXT_CHAT_EVICT=1`, `ORGANON_NEXT_PARALLEL_START=1`,
`ORGANON_NEXT_BROWSER=1` and `ORGANON_NEXT_AUTH_QUARANTINE=1`, and the coordinator deletes inherited values, so `next-terminals-off`
turns them off with the rest. Only the Rust host reads these flags.

Dev-app E2E (2026-12-25, independent tester, fake ACP agent and a throwaway home, no quota):
7 of 8 PASS, 1 partial.

- **Create in Rust.** A new chat is created in Rust; `originalPaths` showed only
  `sessions.closedMidTurn`.
- **Side-by-side starts.** With a 1.5 s agent start, two chats at once took 1604 ms against
  1575 ms for one.
- **Same command id.** Sending the same command id twice gave one chat and one agent.
- **Eviction at the cap.** The ninth and tenth chats stopped the oldest unshown resting agents.
  Shown chats and chats with an open stream were kept. A stopped chat restarted on its next
  message, under a new id that the old one follows.
- **All eight busy.** The UI showed "Too many chats are open. Close one and try again."
- **Browser.** `organon browser` list, open, navigate, screenshot, eval and console, plus
  `organon browser cdp` (Runtime.evaluate, Page.navigate) against a local page. No browser call
  reached Node.
- **`next-terminals-off` round trip.** Passed.
- **Partial: 7-15.** In the app, the desktop's own `loadToken` quarantines a corrupt file before
  the Rust host reads it. So Rust's quarantine is covered by unit tests only.
- **Found, not from #526:**
  - After the desktop quarantines the file, host-service respawn reports "no config available"
    until a good file returns.
  - A create refusal is shown under the "no conversation to open yet" heading.

  Both are queued as follow-ups.

Evidence: `~/.organon/e2e-ui-followup-evidence/chat-browser-switch-2026-12-25/`.

Installed 2026-12-25 11:59 as install-526 (main `b6937f4605`): signature, bundle hashes, local
API, chat read and profile migration pass; host-service runs with the five new flags. Shortly
after the restart the installed front door showed rustCalls 105, originalCalls 1
(`sessions.closedMidTurn`), probeCalls 2. Installed UI not exercised.

### 6-3e-c results

Usage switched on with the other next flags, 2026-12-24: the desktop's `nextTerminalsEnv` adds
`ORGANON_NEXT_USAGE=1`, and the coordinator deletes an inherited value, so `next-terminals-off`
turns it off with the rest; host-service's boot gate reads the same name.

Dev-app E2E (2026-12-24, independent tester, two runs, the second after a reboot). Safety setup:
a debug front door, so the debug-only test URL variables point every provider at a local fake
server or a closed port (D-112); a fake `security` that never returns a credential first on
`PATH` for Node and a second fake for Rust through `ORGANON_SECURITY_BIN`; a throwaway home whose
shell rc files put the fakes first, since host-service takes `PATH` from `zsh -ilc` (checked with
`ps eww` before every start); a canary read first; no provider quota spent and the real Keychain
never used. Routing read from host-service's own request log (Node seeing only the `OPTIONS`
preflight) and from the fake server's log.

| # | Check | Result |
|---|---|---|
| 1 | the desktop's no-argument `usage.quota` answered by Rust from one load per five minutes; the Claude page shows the fake readings | pass |
| 2 | `forceRefresh` makes exactly one new request per provider (Claude usage and profile, Codex) | pass |
| 3 | a legacy settings row with no pointer file: Node answers and migrates it, later reads stay in Node through the window a forced read extends, then Rust answers again | pass |
| 4 | history (7 and 30 days) and `leaderboardPayload` answered by Rust with Node paused | pass |
| 5 | `prepareAccount` and `setDefaultAccount` of a profile in Rust: session-share links, ledger, shared settings keys and 11 managed hook events, pointer written; the same steps in Node give an identical tree and a byte-identical `settings.json` | pass |
| 6 | `removeAccount` in Rust: the same four Keychain delete commands as Node (fake `security`), folder removed, pointer reset, cache dropped | pass |
| 7 | boot provisioning: Rust repairs a deleted hook and logs it, Node logs no run of its own, a vanished Codex folder is not recreated | pass |
| 8 | chat pools and `defaultAccountAtLimit` reading the Rust cache | not exercised (needs a real chat); covered by the `front_door` and lib tests |
| 9 | `next-terminals-off`: every usage call goes to Node with byte-identical history and leaderboard answers, Node provisions at boot; the flag is back once the file is removed | pass |

Notes, none blocking: with Node paused the Claude page's quota card waits on Node's
`accountPools.get` and `providers.diagnostics` in the same batch, and the first streamed line of a
mixed batch took about 2 seconds. A second front-door kill inside the stability window left
host-service alone for that session, by design (`frontDoorFailed`).

Installed 2026-12-24 09:17 (PR 474 build, merge `11522c8e`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and `ORGANON_NEXT_USAGE=1`
on host-service beside the earlier next flags. macOS showed a Keychain prompt at 09:14, right after
the start. Not exercised in the installed app: the Usage page with the owner's real accounts.
Rollback: the PR 466 bundle is kept in `install-474`.

### 6-3d-1 results

The Claude and Codex half of the original's `collectUsageEntries` in Rust, 2026-12-23, not
answering yet: `procedures/usage/history.rs` walks the transcript folders the way `logs.ts` does
and parses lines the way `parse.ts` does, reading 64 KiB chunks and holding one line of at most
32 MiB at a time. `usage.history` and `usage.leaderboardPayload` also read eleven more agents'
stores (Cursor's over its API), so both stay with Node until 6-3d-5.

Inputs JavaScript reads its own way return `Unreproduced`, so the original answers: non-ISO or
local timestamps, lone surrogate escapes in a value that is read, numbers past f64, non-string
ids, models or uuids, a label cut inside a surrogate pair, a line past 32 MiB that is not ASCII,
and a relative `CLAUDE_CONFIG_DIR`.

`tests/usage_history.json` holds scratch homes whose expected output came from the original
collector under Node 22 with `Date.now` pinned. Tests read only those scratch homes, never the
real `~/.claude` or `~/.codex`.

### 6-3d-2 results

The original's `computeUsageHistory` over the Claude and Codex entries in Rust, 2026-12-23, still
not answering: the rate tables and cost arithmetic of `pricing.ts` in the original's operation
order, `model-provider.ts`, `step-stats.ts`, `buildCwdLabels` over host.db's workspaces and
projects rows (read-only, the original's own SELECTs), and the daily buckets, drilldowns and
totals of `aggregate.ts` with its key order, stable sorts and top-24 and top-20 cuts.

Local days follow the process's time zone through SQLite's `localtime` modifier, so no new
dependency. A local time the clock skips or repeats takes the offset from before the transition,
as ECMAScript does. Times outside 1971 to 2037, a `__proto__` project label and a non-finite total
go to the original.

`tests/usage_history_aggregate.json` comes from the original under Node 22 with the clock pinned,
one process per zone: UTC, America/New_York across both DST switches, Asia/Makassar, and
America/Santiago with a skipped and a repeated midnight hour. Each zone runs in a child test
process with the same `TZ`. Open from the review: the zone data is the OS's (Node uses ICU's
copy), two transitions within 36 hours are not covered, and the per-zone child needs tzdata on
Linux, where CI does not run it.

### 6-4e-4d results

`workspaces.create` and `workspaces.createLocal` in Rust behind `ORGANON_NEXT_WORKSPACE_CREATE=1`,
2026-12-23, not switched on. `procedures/workspace_create/saga.rs` composes the 6-4e-4a to 4c
pieces in Node's order: launch validation, project checks, id retry, plan and prefix, the worktree
add inside the project's worktrees root, branch config, the DB insert with rollback of our own
worktree, naming, Claude context, agent launches, and the setup and command terminals. Anything
Rust does not run the same way (a `taskId`, `pr`, `worktreePath`, an enqueued call or invalid
input) goes back to Node before any write. With the flag off the original answers everything.

From the review, fixed before merge: a setup config this host cannot read after the add now gets
a setup terminal that prints why and fails, as the original's `invalidConfigCommand` does,
instead of no terminal; a lost `launchAgents` answer is asked again for 10 seconds, not 60, and
the agent's result says its start could not be confirmed; the saga's tests run git without the
owner's git config. Tests run on scratch repositories only (D-59).

### 6-4e-4e results

`workspaces.createEnqueued`, `workspaces.createLocalEnqueued` and the PR path of `create` in Rust
behind the same flag, 2026-12-23, not switched on. The enqueued calls check cheaply, answer
`{ workspaceId }` at once, run the create in the background, and settle it with
`workspace:create-settled` over the bridge. A create Rust hands back after that answer goes to the
original's own enqueued call. The PR path checks out a same-repository PR's head branch (or
`refs/pull/<n>/head`) as `materializePrBranch` does, and rolls back the branch and worktree on a
failed insert. Fork PRs, a branch already in a worktree, and `gh` failures go back to Node before
any fetch. Tests use a fake `gh` and a local bare origin.

From the review, fixed before merge: a handed-back enqueued create sends its failed settle only
when the original was not reached or answered an error (after a timeout it may still run the
create); the hand-back forwards `x-organon-user-id` and `x-organon-client-machine-id`, so the
original records the creator; a PR create whose worktree path is taken answers `CONFLICT` here,
since the original's PR rollback would remove that path. QA at the reviewed head:
`--lib workspace_create` 42 passed, 1 ignored (the terminals test, ignored before), and
`--lib bridge` 20 passed. Open, not blocking: a total timeout during connect that reqwest does not
mark as a connect error counts as reached, so its pending row is not settled; `git_env` keeps a
`cfg!(test)` branch in production code. A real PR create against GitHub is not exercised.

### 6-3d-3 results

The other local agents' usage collectors in Rust, 2026-12-23, still not answering: Antigravity,
Grok, OpenCode (its database, else the legacy JSON tree), Pi and OMP, fx, Muse, Copilot, Devin
and Hermes, with `costUsd` on the entries that report one and their scanned-file counts. Stores
open read-only (the same as `fileMustExist`, 5-second busy timeout), SQLite rows stream one at a
time with the original's own SQL, JSONL files stream line by line, and whole-file JSON reads stop
at 32 MiB. Cursor stays out until 6-3d-4.

Where the original's collector throws, Rust adds what the original adds: nothing for a rejected
collector, 0 where its catch returns 0, and the rest of a file skipped where its line loop stops.
Inputs read in a way not reproduced exactly hand back to Node: a recursion limit, a number out of
range or a lone surrogate in a line, truthy non-string models, labels, cwds or keys, non-ISO or
zone-less times, blob or non-UTF-8 cells, relative data folders, and JSON files over 32 MiB.

`tests/usage_history_collectors.json` holds scratch homes for every agent with the original's
output under Node 22; tests feed the environment through a closure, so no real home is read. QA
review: no blocking findings, `--lib procedures::usage` 23 passed. Open: label order can differ
from the original for a session id two agents share (the original's synchronous collectors set
their labels first; 6-3d-5 runs them first), the bound cutoff is an integer where the original
binds a real (same result for the columns read), and a non-ISO or zone-less Devin
`metadata.created_at` hands the whole answer back to Node, where the original falls back to the
row's `created_at`.

### 6-3d-4 results

Cursor's usage history collector in Rust, 2026-12-23, still not answering. Events come from
Cursor's dashboard RPC with the CLI's stored login (the Keychain item through `/usr/bin/security`,
else `auth.json`), cached five minutes per cutoff as in Node, then are attributed to workspaces
through the `md5(cwd)` chat folders, with titles from each chat's `store.db`, opened read-only.
The base URL is `ORGANON_CURSOR_API_URL` in debug builds only (D-112); the token is sent only as
the bearer and never logged. Adds the `md-5` crate (MIT OR Apache-2.0).

`tests/usage_history_cursor.json` holds a scratch home and a fake API's answers with the
original's output; tests use a fake `security` and a local fake server, so no Keychain or quota
is touched. From the QA review, fixed before shipping: a failed HTTP client build hands the read
back to Node instead of falling back to a default client that reads the system proxy; the Cursor
Keychain read waits without a short timeout, as Node's `execFile` sets none; the client sends
undici's default headers; and `Number(true)` reads as 1.

### 6-3d-5 results

`usage.history` and `usage.leaderboardPayload` answer in Rust behind `ORGANON_NEXT_USAGE=1`,
2026-12-23, still off (the flag switches on in 6-3e). Ported: leaderboard days (UTC buckets,
`toFixed(6)` with JavaScript's tie rounding), factory days and agent PRs from host.db through the
read-only connection. Cursor's events are fetched first, the store scan runs in
`spawn_blocking`, and any input not reproduced exactly hands the call back to Node. The
synchronous collectors (Copilot, Devin, Hermes) now run first, since their labels land first in
Node, which closes the label-order note from 6-3d-3.

`tests/usage_history_leaderboard.json` holds the original's output for scratch homes and DBs;
`front_door.rs` checks the routing with the flag off and on. The 110-second timeout answer
(Node's `[usage-worker] Task "usage/history" timed out after 110000ms`, with the scan stopped)
lands with the 6-3e prep.

### 6-3e-prep results

Groundwork for the usage switch, 2026-12-23, still off. One quota cache per host run lives on
`Ctx`. A quota read handed to Node keeps the reads after it in Node until Node's five-minute
readings lapse (a forced refresh extends the window), so the two caches never poll Anthropic in
the same window. `usage::quota_accounts` gives `usage.quota`'s accounts from the Rust cache, with
`getDefaultAccountSelections` read only (a legacy column with no pointer file, which Node would
migrate, is handed back); the chat pools and `defaultAccountAtLimit` try it before the bridge, and
the front door passes none until the switch. `usage.history` and `usage.leaderboardPayload`
coalesce concurrent calls per day count, like Node's worker. A read past 110 seconds answers
Node's own error, `[usage-worker] Task "usage/history" timed out after 110000ms` (and
`usage/leaderboard-payload`), instead of handing back, which would start a second full scan in
Node; the blocking walk checks a stop flag before each file and folder, so it ends too. Cursor's
fetch runs alongside the walk, as Node's collectors run together. QA re-check: no blocking
findings.

### 6-3e-a results

`usage.quota` answers from the host's one quota cache behind `ORGANON_NEXT_USAGE=1`, 2026-12-23,
still off. `forceRefresh` is honoured, and `isDefault` is read per call after the quota, as Node
reads it. Input zod would refuse, and any case the port does not model, goes to Node. With the
flag on, the native chat's account pools and the memory review's `defaultAccountAtLimit` read the
same cache instead of asking Node over the bridge.

From the cross-review, fixed before shipping: the desktop's `usage.quota.query()` with no argument
arrives as superjson's root undefined (`{"json":null,"meta":{"values":["undefined"],"v":1}}`),
which the object reader refused, so every desktop read would have gone to Node and its cache;
`input::plain` now reads it as no input. `front_door.rs`
`usage_quota_answers_here_only_when_switched_on` checks the route: Rust with the flag on, Node
with it off or for input zod refuses. Its host has a scratch home, a fake `security` and every
provider URL on a closed local port, so no login or quota is touched. Open: answers with real
accounts are covered by the lib fixture only, until the 6-3e-c E2E.

### 6-4e-4f results

Workspace create switched on with the other next flags, 2026-12-23: the desktop's
`nextTerminalsEnv` adds `ORGANON_NEXT_WORKSPACE_CREATE=1`, and the coordinator deletes it when
there is no front door, so `next-terminals-off` turns it off with the rest at the next host start.

Dev-app E2E (2026-12-23; throwaway home, scratch repository with a bare origin, a stand-in
`claude` first on `PATH`, no prompt sent and no quota spent; routing read from host-service's
own request log and the renderer's `/events` frames):

| # | Check | Result |
|---|---|---|
| 1 | create with AI naming: answered by Rust, naming ran the stand-in, row, worktree and branch renamed (the first create on a fresh host goes to Node by design: no `host_settings` row yet) | pass |
| 2 | create with a typed name | pass |
| 3 | typed branch: new, existing local, remote-only (tracks the remote), a tag (Node's error text, byte for byte) | pass |
| 4 | `createLocal`: "local", "local 2", "local 3", as Node's `nextLocalWorkspaceName` | pass |
| 5 | `createEnqueued` and `createLocalEnqueued`: `{ workspaceId }` in 35 to 40 ms, then `workspace:create-settled`; a failure settles with Node's error | pass |
| 6 | setup and command terminals run in the new worktree; an unreadable committed config gets the failing setup terminal | pass |
| 7 | agent launch with the stand-in CLI in the new worktree | pass |
| 8 | hand-backs reach Node: a branch in another worktree (adopted), a taken path (CONFLICT, file kept), a `taskId`, an unknown project, an enqueued create handed back after its answer (Node settles it, creator recorded) | pass |
| 9 | `next-terminals-off`: the flag is absent and every create goes to Node | pass |

Not exercised: a create from the UI composer (it starts a real Claude chat; the same saga was
driven through tRPC with the renderer's own headers) and a PR create against GitHub. Found
during the run and fixed before the switch, in both hosts: a typed branch starting with `-` was
passed to git as an option (`-b -D` deleted a branch); `planBranchSource` now refuses it with
BAD_REQUEST ([#450](https://github.com/viko-nexus/organon/pull/450)).

Installed 2026-12-23 22:55 (PR 451 build, merge `f7538395`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and
`ORGANON_NEXT_WORKSPACE_CREATE=1` on host-service beside the earlier next flags. Not exercised in
the installed app: a create from the UI. Rollback: the PR 443 bundle is kept in `install-451`.

### 6-4e-4g results

`workspaces.createSession` in Rust behind `ORGANON_NEXT_WORKSPACE_SESSION=1`, 2026-12-23, off. A
project-less session workspace is a new git repository on `main` in its own folder under
`<app home>/sessions`, named from the typed name, or a friendly name with the id's first eight
characters, deduped against the folders and every session row. As `create-session.ts` does, the
row is inserted and announced, the naming job is asked for when a prompt comes without a name, and
the agents and the command terminal start together. Inputs it does not reproduce, a command with
no terminal layer, and a failed claim that is not a lost race go to Node before any folder is
made. In tests only, the scaffold's `git init` and first commit run with
`GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1` and a fixed identity; production keeps
Node's git config.

Cross-review (Dev B): parity OK; one low note, a dangling symlink at the folder path is treated
as a lost race and handed back. Tests: `--lib workspace_create`, `--lib project_` on scratch
folders only.

Switched on 2026-12-23: the desktop's `nextTerminalsEnv` adds `ORGANON_NEXT_WORKSPACE_SESSION=1`,
and the coordinator deletes an inherited value, so `next-terminals-off` turns it off with the
rest. Dev-app E2E (throwaway home, a stand-in `claude` first on `PATH`, no prompt sent and no
quota spent; routing read from host-service's own request log):

| # | Check | Result |
|---|---|---|
| 1 | "New session" from the UI (friendly folder name) and a typed name: repository on `main` with "Initial commit", type session, no project, in the sidebar; Node saw only the preflight `OPTIONS` | pass |
| 2 | id-based folder; naming renamed the row, the branch stayed `main`; the stand-in agent started in the folder | pass |
| 3 | the same id again returns the same row, no new folder, no second launch | pass |
| 4 | dedupe: a second typed name gets `-2`; after a destroy (row archived, folder removed) a reused name gets `-2` too | pass |
| 5 | CLI `--session --command`: the "Command" terminal ran in the session folder | pass |
| 6 | CLI without a project or agent answered by Rust; with `--agent claude --prompt` the CLI sends `model`/`effort` as undefined, which hands back to Node by design | pass |
| 7 | an automation's call shape (non-batch POST on the public port, `tags: ["automation"]`, bearer) answered by Rust, tag stored | pass |
| 8 | `next-terminals-off`: the flag is absent and Node creates the session | pass |
| 9 | every sessions folder has a row; no orphans or `.tmp` left | pass |

Not exercised: a real scheduled automation run (it would start a real chat). CLI agent sessions
stay on Node until `undefined` model and effort are read the way zod reads them.

Installed 2026-12-24 00:34 (PR 461 build, merge `11f036ed`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and
`ORGANON_NEXT_WORKSPACE_SESSION=1` on host-service beside the earlier next flags. Not exercised in
the installed app: "New session" from the UI. Rollback: the PR 455 bundle is kept in
`install-461`.

### 6-4f-a results

The core of workspace-fs's `FsWatcherManager` in Rust, 2026-12-23, not on `/events` yet:
`file_watch.rs` keeps one notify (FSEvents) watch per folder, shared by its subscribers, with the
initial overflow, the 75 ms debounce, per-path coalescing, type reads with the known-type memory,
rename pairing (parent key, then basename, then the single remaining pair) and the throttle of 500
events per 200 ms. It prunes `.git`, worktree folders, nested repositories and the folders git
ignores whole, as host-service sets the manager up. Coalescing and rename pairing are checked
against `tests/watch_event_vectors.json`, made from workspace-fs's own functions by
`scripts/watch-event-vectors.ts`. Tests use temporary folders only. The file is never copied: a
copy is a clone on APFS, which watchers see as a change.

### 6-4f-a-2 results

Recovery and overflow pacing in the Rust watcher, 2026-12-23, still not on `/events`. A deleted or
renamed-away watch folder is let go and looked for every 2 seconds; once back it is attached again,
a probe file proves the new stream hears, and the subscribers get one create of the folder. An
FSEvents overflow is answered by one overflow event a window after the last one (5 seconds,
doubling to 60, reset after 120 quiet seconds), and the folder is checked for five seconds.
`Watches::is_path_pruned` tells whether a path needs its own watch.

Checked side by side with `@parcel/watcher` 2.5.6 on scratch folders: its ignores also drop the
`.git` and worktree folders themselves, an atomic save is a delete of the temporary file and a
create, and a path's kind comes from all it saw in the batch, as parcel reads FSEvents flags. So
the per-path coalescing of 6-4f-a is removed with its vectors; rename pairing keeps its vectors.

From the review, fixed before merge: the probe was removed only on resume, on its 4-second limit
or on suspend, so a watch dropped inside that window left `.organon-watcher-probe-<n>` in the
worktree. The watcher now removes it on drop, as Node does in `verifyStreamLiveness`'s `finally`
(test `a_probe_is_removed_when_the_last_subscriber_leaves_while_it_waits`). A user's own file of
that name is truncated and removed, as Node does too. Tests: `--lib file_` 26 passed at the 6-4f
stack head, clippy clean.

### 6-4f-b results

The `fs:` frames of `/events` in Rust behind `ORGANON_NEXT_FILE_EVENTS=1`, 2026-12-23, not switched
on. The front door takes `fs:watch`, `fs:unwatch`, `fs:watch-file` and `fs:unwatch-file` from each
client, so the original no longer gets them; every other message still goes there. Per client, as
`event-bus.ts` does: one folder watch per workspace, `fs:events` frames, the original's error frames
and texts, at most 256 file watches, the inside-the-workspace check, and a file watch only where the
folder watch is blind (`Watches::is_path_pruned`). `watchSingleFile` is ported: a watch of the
file's folder settled 75 ms after each event, and a 2-second poll while the path is missing or is a
folder. With the flag off the frames are the same bytes as before (test
`flag_off_leaves_fs_watches_to_the_original`).

From the review, fixed before merge: with the flag on nothing in host-service watches the root, so
`patchSearchIndexesForRoot` never ran and Node's idle-based cache could keep a searched index stale
for good, while Rust's `filesystem.searchFiles` still hands some queries back to Node. Node's
search now walks the tree each time while the flag is on (`search.test.ts`). Rename events keep
Node's public key order (`internalToFsWatchEvent`). Open: one FSEvents watcher and thread per file
watch (up to 256 per client; real counts are small because a file watch is made only where the
folder watch is blind). Tests: `--lib file_` 26 and `--test file_events` 3 passed, clippy clean;
CI does not run these tests.

### 6-4f-c results

File watching switched on with the other next flags, 2026-12-23: the desktop's `nextTerminalsEnv`
adds `ORGANON_NEXT_FILE_EVENTS=1`, and the coordinator deletes it when there is no front door, so
`next-terminals-off` turns it off with the rest at the next host start.

Dev-app E2E (2026-12-23, run by a developer who did not write the code; throwaway home, scratch
repository and workspace, no agents, no quota). To prove routing, host-service was paused with
`kill -STOP` and `fs:events` still had to reach the renderer (CDP frame log); host-service's own
request log showed what reached Node.

| # | Check | Result |
|---|---|---|
| 1 | Files tab live with Node paused: new file and folder within about 100 ms; nothing for `.git` or ignored folders | pass |
| 2 | rename of a file and a folder | pass |
| 3 | delete of a file and a whole folder | pass |
| 4 | atomic save (vim): one event, see the note | pass |
| 5 | open file reloads on an outside change; a watched file under `.git` within about 90 ms; delete and recreate within 1.8 s | pass |
| 6 | workspace root deleted and recreated: recovered in about 1.5 s, no probe file left | pass |
| 7 | the 257th file watch: "Too many file watches for this client" | pass |
| 8 | front door killed: the renderer reconnects in about 4.5 s, resends its watches, gets an overflow, reloads | pass |
| 9 | error frames: "Workspace not found", and "watch-file path must be inside the workspace" for an outside, a `..` and a sibling-prefix path | pass |
| 10 | `next-terminals-off`: no next flags, file events come from Node again; removed: flags back | pass |
| 11 | a search handed back to Node finds a file created just before | pass |

Notes, none blocking: an atomic save by temporary write and rename gives one `rename` from the
temporary name in Rust, where Node gives `update`, the same `rename`, then `update`; measured
latency was about 90 ms against the 75 ms debounce; after a reconnect, changes to an open file
arrived twice, because the renderer sends `fs:watch` and `fs:watch-file` together and the file
watch is made before the folder watch is ready (Node's rule in `watch.ts` is the same; not checked
on Node exactly).

Installed 2026-12-23 23:20 (PR 455 build, merge `cb356652`) and verified by the installer:
signature, bundle hashes, local API, chat sessions, profile migration, and
`ORGANON_NEXT_FILE_EVENTS=1` on host-service beside the earlier next flags. Not exercised in the
installed app: the Files pane and editor reloads. Rollback: the PR 451 bundle is kept in
`install-455`.

