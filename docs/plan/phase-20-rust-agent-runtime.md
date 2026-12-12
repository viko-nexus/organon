# Phase 20 · The agent runtime moves to the Rust host

**Status (2026-12-12): [ACP spike](https://github.com/viko-nexus/organon/pull/276) done;
[read side](https://github.com/viko-nexus/organon/pull/277) installed and
[verified](https://github.com/viko-nexus/organon/pull/279). The Step 3
[isolated child-environment build](https://github.com/viko-nexus/organon/pull/300) is
[installed and recorded](https://github.com/viko-nexus/organon/pull/301); production chat still runs in Node.**
The owner chose to move the agent runtime into the Rust host now, before the rest of phase 19's
fallback, so the fallback, the handoff and the return to the first provider run entirely in the
host, for every chat, on screen or not (option A of 2026-12-12).

## What the agent runtime is today (commit dda90087c)

| Part | Where | Size (lines, no tests) |
|---|---|---|
| `chat-runtime`: harnesses (ACP client, Claude, Codex, usage limits, turn failures) | [`app/packages/chat-runtime/src/harness`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/chat-runtime/src/harness) | 9,217 |
| `chat-runtime`: sessions, commands, journal, stream, router, projection, replay, db, other | [`app/packages/chat-runtime/src`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/chat-runtime/src) | 5,348 |
| host-service `chat-v3`: ACP catalogue, launch, login, attachments, retention, resume, the `/chat-v3/trpc` and `/chat-v3/sessions/:sessionId/stream` routes | [`app/packages/host-service/src/chat-v3`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/host-service/src/chat-v3) | 2,317 |

How each agent runs ([acpCatalogue.ts](https://github.com/viko-nexus/organon/blob/dda90087c/app/packages/host-service/src/chat-v3/acpCatalogue.ts)):
- **Gemini, OpenCode, Antigravity** speak ACP from their own CLI (`--acp`, `acp`).
- **Claude, Codex and Pi** go through ACP translators that ship as npm packages
  (`@agentclientprotocol/claude-agent-acp`, `@agentclientprotocol/codex-acp`, `pi-acp`), started as
  Node processes (Electron's binary with `ELECTRON_RUN_AS_NODE`).

## What moves and what stays

- **Moves to `app-rs`:** the ACP client, session and turn handling, the chat database
  (`chat.db`, same schema and migrations), the journal and stream, steering and queueing, usage-limit
  and turn-failure detection, handoffs, memory and instruction injection, attachments, retention,
  resume after an update, and the `/chat-v3` routes. Rust has an ACP crate,
  `agent-client-protocol` 5.9.0 on crates.io (seen 2026-12-12, not yet tried).
- **Stays as it is:** the translators for Claude, Codex and Pi stay Node processes; the Rust host
  starts and drives them, as host-service does today. The renderer's chat UI and its calls do not
  change. Chats keep working the same for the owner (D-94).

## How

The Rust front door answers supported chat reads and sends other calls to host-service. Tests
compare the plain-JSON chat tRPC responses with the Node router and exercise WebSocket fallback.
A session is owned by one host from start to end, so a session never moves between hosts
mid-turn.

1. [x] **Spike.** A Rust ACP client drives `agy acp` and `gemini --acp` for one prompt and one turn,
   then the Claude translator; measure memory against today's runtime. Decide whether the
   `agent-client-protocol` crate is used or the messages are written by hand. Done 2026-12-12
   ([`1db24f444`](https://github.com/viko-nexus/organon/commit/1db24f444), [D-99](../product/decisions.md#d-99--2026-12-12--the-rust-acp-client-is-hand-written-json-rpc-over-tokio-not-the-agent-client-protocol-crate)).
2. [x] **Read side.** `chat.db` reads: session lists, history, and stream replay of a closed
   session. The local implementation reads a SQLite snapshot without creating or migrating the
   database. Node initializes the chat runtime, supplies live metadata, and subscribes from the
   last Rust replay cursor so a settling or resumed chat can still publish. Unsupported calls
   and replay resets stay with Node.
   - [x] Implementation and fixture verification, 2026-12-12 ([#277](https://github.com/viko-nexus/organon/pull/277)).
     The tRPC differential test matched all six responses. The independent review attempt was
     rate-limited; the local review covered startup recovery, authentication, and replay bounds.
   - [x] Installed and verified 2026-12-12 ([build #277](https://github.com/viko-nexus/organon/pull/277)).
     Signature and bundled hashes matched. The desktop API, Rust session list and history reads,
     and closed-session WebSocket replay passed. No visual UI check was run.
   - [x] Resource snapshot comparison: desktop main 271 to 274 MB and Node host 195 to 164 MB
     (resource journal, 09:39:38 and 10:11:32 UTC); Rust host RSS 15.7 to 52.8 MiB (`ps`).
     These snapshots reflect different workloads and do not establish a performance trend.
3. [ ] **New sessions in Rust** for the native-ACP agents (Gemini, OpenCode, Antigravity): launch,
   prompt, stream, cancel, close, with host-service still serving the others.
   - [x] Extract the ACP stdio transport and reuse it in the spike. Four subprocess tests cover
     two turns, cancel, permission refusal, EOF, and an interrupted pipe write. Installed and
     verified 2026-12-12 ([#280](https://github.com/viko-nexus/organon/pull/280)): signature and
     bundle hashes match; the desktop API and the existing Rust chat list route answered.
     This release does not use the new transport in the front door.
   - [x] Persist Rust ownership and typed session events in the shared journal, 2026-12-12
     ([#282](https://github.com/viko-nexus/organon/pull/282)). Node reads the current cursor but
     cannot settle, close, or purge Rust-owned rows. The tests use temporary databases.
     The signed retry was installed and reopened the same day at 19:17 WITA. Both bundle
     hashes matched; one Organon window was visible, and the desktop API and existing Rust
     chat list returned HTTP 200. The previous bundle is available for rollback.
   - [ ] Reserve ownership on create and route plain-JSON tRPC and WebSocket by owner. Check the
     CLI session and pane-close paths that currently call Node directly. No production session
     uses the Rust writer yet.
   - [x] Record text turn start, completion, interruption, and failure atomically in the Rust
     journal, 2026-12-12 ([#285](https://github.com/viko-nexus/organon/pull/285)). A front-door
     fixture verifies the existing chat route can replay the prompt and reply. Installed at
     19:31 WITA: signature and both bundle hashes matched, LaunchServices reopened Organon
     with one visible window, and the desktop API and Rust chat list returned HTTP 200.
     The release does not activate Rust-owned production turns.
   - [x] Handle one explicit ACP permission choice at a time in the isolated path, 2026-12-12
     ([#290](https://github.com/viko-nexus/organon/pull/290)). The fixture covers an offered
     choice, rejection of unknown and duplicate answers, malformed requests, and cancellation
     without granting a pending request. No provider calls or production routing changes.
     The signed build reopened Organon at 20:24 WITA and was verified at 20:26. Both hashes
     matched, one desktop window was visible, and the desktop API and Rust chat list returned
     HTTP 200. The previous bundle is available for rollback.
   - [x] Confirm the Antigravity `accept-edits` startup mode before creating a Rust-owned session,
     2026-12-12 ([#293](https://github.com/viko-nexus/organon/pull/293)). The isolated fixture tests
     the config-option exchange and Node fallback with no Rust row when the mode is not confirmed.
     This build supported synchronous mode options only.
     The signed build reopened Organon at 21:01 WITA and was verified at 21:02. Both bundle hashes
     matched, one app window was visible, and the desktop API and Rust chat list returned HTTP 200.
     The previous bundle remains available for rollback.
   - [x] Handle legacy ACP v1 mode lists and delayed mode updates in the isolated path, 2026-12-12
     ([implementation](https://github.com/viko-nexus/organon/commit/cf721a471cbdc430b31f12d515f80819adb1f6f7)).
     The fixture ignores updates for a different session, accepts a valid update when the legacy
     list is empty, and cancels permission requests during startup. The signed [#296 build](https://github.com/viko-nexus/organon/pull/296)
     reopened Organon at 21:24 WITA and was verified at 21:25. Both bundle hashes matched, one window
     was visible, and the desktop API and Rust chat list returned HTTP 200. The previous bundle
     remains available for rollback. Production routing is unchanged.
   - [x] Resolve the isolated ACP working directory from the registered workspace, 2026-12-12
     ([implementation](https://github.com/viko-nexus/organon/commit/d339dfaa1adcd298b1154d9046e51a51b39a4399)).
     Fixtures verify the process and `session/new` use the same stored path and that a missing
     workspace or directory falls back before spawning a process or claiming ownership.
     The signed [#298 build](https://github.com/viko-nexus/organon/pull/298) reopened Organon at
     21:42 WITA and was verified at 21:43. Both bundle hashes matched, one window was visible, and
     the desktop API and Rust chat list returned HTTP 200. The previous bundle is kept for rollback.
   - [x] Limit the isolated ACP child environment to basic CLI settings and trusted workspace
     metadata, 2026-12-12 ([implementation](https://github.com/viko-nexus/organon/commit/aadd01ede4bc74eb7608a533e4528552094619d2)).
     Subprocess tests verify that host credentials are not inherited. This is not full launch parity.
     The signed [#300 build](https://github.com/viko-nexus/organon/pull/300) was installed and
     verified at 22:19 WITA. Both bundle hashes matched, the signature passed, and the desktop API
     and Rust chat list returned HTTP 200. The installed UI was not checked. The previous bundle is
     kept for rollback.
   - [ ] Reuse Antigravity environment and agent settings, preserve approvals, and connect the
     journal to the ACP process and live stream. Fall back only before a Rust session is
     accepted; never retry a Rust-owned mutation on Node.
   - [x] Verify the isolated front-door path, 2026-12-12 ([#288](https://github.com/viko-nexus/organon/pull/288)).
     The fixture passed two prompts, reconnect from a durable cursor, cancel, close, duplicate
     request handling, unauthorized WebSocket rejection, and Node fallback. The signed build
     was installed and reopened by LaunchServices at 20:02 WITA. At 20:04, both bundle hashes
     matched, one window was visible, and the desktop API and Rust chat list returned HTTP 200.
     The previous bundle remains available for rollback. The native path stays disabled in production.
   - [ ] **Antigravity live gate:** verify two real turns, reconnect, cancel, and Node fallback before cutover.
     The real 2026-12-12 run through the isolated path was blocked by provider quota. The earlier
     transport-only run also hit quota on its second prompt despite `stopReason: end_turn`.
     Neither is a two-turn live pass. Production launch parity, full approval parity, and direct
     CLI/pane-close routing remain unimplemented; the desktop still uses the Node runtime.
   - [ ] **OpenCode:** verify its ACP launch, turns, approval, resume, and fallback before enabling it.
   - [ ] **Gemini:** revisit live account support. The rejected `session/new` in the spike does not
     count as acceptance. Leave Node routing unchanged until a supported account passes.
4. [ ] **Claude, Codex and Pi** through their translators.
5. [ ] **Usage limits, turn failures and handoffs** in Rust; phase 19's fallback steps 2 to 5 are
   built here.
6. [ ] **Memory and instruction injection, attachments, retention, resume after an update.**
   Verify resume for each supported provider; this is also the open resume check from [phase 14](phase-14-owner-review-2026-12-01.md).
6a. [ ] **Agents take effect in chats (phase 19 step 8 rest, D-98):** an agent's Instructions
   and Rules (permissions) go into its chats; the phase 4 roles become agents (name, title,
   instructions from `agents/<role>.md`, rules from `roles/<role>.settings.json`); the Deployer's
   stop-for-a-yes applies in chat too; then the role rows under the Claude provider are removed.
7. [ ] **host-service's `chat-v3` retires**; phase 13's milestone B then needs no TypeScript agent
   runtime.

Each step: one PR, its tests, one review round, a check in the installed app, and the resource
journal compared before and after (D-61's performance rule).

## Step 3 execution order

1. Start with Antigravity (`agy acp`), the native agent that completed a prompt in step 1. Add
   Rust-owned session creation and agent lifecycle behind the front door without changing the UI
   contract. Give each session one owner and route its prompt, stream, cancel, and close to that owner.
2. Exercise first and second turns, reconnect, cancel, close, launcher failure, and Node fallback
   with a temporary database. Then run a real Antigravity smoke test and compare host resources.
3. Add OpenCode and Gemini behind the same ownership path after checking their actual ACP behavior.
   Do not count Gemini's rejected `session/new` as a passing live test. Claude, Codex, and Pi remain
   in Node until step 4.

## Risks

- Chat is the core of Organon: a wrong port shows at once. Mitigated by the per-session owner,
  the fallback to host-service and record/replay.
- The translators' behaviour is only known from their output; a Rust client must handle every
  ACP message they send (steering, async tasks, permission prompts).
- Size: about 17,000 lines of TypeScript, several phase 13 waves of work (estimate, not counted
  in detail).

## Step 1 spike results (2026-12-12, D-99)

Example: [`app-rs/crates/host/examples/acp_spike.rs`](https://github.com/viko-nexus/organon/blob/1db24f444/app-rs/crates/host/examples/acp_spike.rs#L1-L388) (release binary: 1.4 MB unstripped, 1.0 MB stripped; 0 new crates; `cargo clippy -- -D warnings` and all 268 `app-rs` tests pass).

| Target | Result | Protocol & updates | Wall time | `acp_spike` memory (`/usr/bin/time -l`) |
|---|---|---|---|---|
| `agy acp` | `end_turn`, reply `"OK"` | v1 (`Antigravity ACP Server`), 5 updates | 5.91s (`5509` ms) | 1.72 MB peak footprint (`ru_maxrss` 210.2 MB incl. child `agy`) |
| `gemini --acp` | `initialize` ok; `session/new` rejected by Google ("no longer supported for Gemini Code Assist for individuals") | — | 3.07s | 2.55 MB max RSS, 1.31 MB peak footprint |
| `claude-agent-acp` via Organon (`ELECTRON_RUN_AS_NODE=1`, `claude` 2.1.326) | `initialize` + `session/new` ok; `session/prompt` returned account 5-hour limit error | v1 | 2.16s | 3.27 MB max RSS, 2.05 MB peak footprint |

Running host comparison on this Mac (`ps -axo pid,rss,command`, 2026-12-12):
- `host-service.js`: 173 MB RSS (observed up to 286 MB earlier in the session).
- `organon-next-host serve`: 17.6 MB RSS (20.4 MB earlier).
- `claude-agent-acp` (Node translator process): 87.8 MB RSS (128 MB earlier).

Decision ([D-99](../product/decisions.md#d-99--2026-12-12--the-rust-acp-client-is-hand-written-json-rpc-over-tokio-not-the-agent-client-protocol-crate)): use hand-written newline-delimited JSON-RPC over Tokio + `serde_json`, not `agent-client-protocol` 5.9.0 (73 crates in its subtree, separate `v1`/`v2` builders and unstable `v2`, strict schemas vs Organon's loose v1+v2 and `_meta` extensions).
