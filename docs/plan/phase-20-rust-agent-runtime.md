# Phase 20 · The agent runtime moves to the Rust host

**Status: done 2026-12-30.** Every chat runs in the Rust host: Claude, 9Router, OpenCode, Codex
and Antigravity. Node's chat runtime (`chat-runtime`, host-service `chat-v3`) was deleted in step
7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673), install-674, [D-128](../product/decisions.md#d-128--2026-12-30--chat-v3-retires-chats-never-go-to-node)). Step 7-r8 ([#677](https://github.com/viko-nexus/organon/pull/677) to [#679](https://github.com/viko-nexus/organon/pull/679), install-680) removed the
Node hand-off code and the chat flags; `~/.organon/rust-chat-on` is no longer read. Phase 13 then
retired host-service (install-688, [D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)). Pi and Gemini CLI no longer
run as chats ([D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)).
Open: the live checks in the installed app in steps 5 and 7, not verified; they need real accounts
or quota.

| Step | State |
|---|---|
| 1 Spike, 2 read side | Done 2026-12-12, read side installed |
| 3 Native agents | Antigravity and OpenCode done; Gemini dropped ([D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)); Antigravity live check passed 2026-12-30 and on the switch ([D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)) |
| 4 Claude, Codex | Built ([#338](https://github.com/viko-nexus/organon/pull/338), [#342](https://github.com/viko-nexus/organon/pull/342) to [#344](https://github.com/viko-nexus/organon/pull/344)); Claude verified live, and in the desktop UI of a test app ([#347](https://github.com/viko-nexus/organon/pull/347)); Codex verified live 2026-12-24 and on the switch ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)); Pi dropped ([D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)) |
| 5 Usage limits and handoffs | Built, host-run move included ([#350](https://github.com/viko-nexus/organon/pull/350)), installed 2026-12-16; a live Claude move seen 2026-12-17; the live Codex move is open |
| 6 Context, attachments, retention, resume | Built ([#337](https://github.com/viko-nexus/organon/pull/337)); Antigravity resume verified live 2026-12-30 |
| 6a Agents and roles in chats | Built 2026-12-16 ([#351](https://github.com/viko-nexus/organon/pull/351)); verified in a test app with the real Claude; installed 2026-12-16 18:00 WITA |
| 7 `chat-v3` retires | Done: deleted in 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673), install-674); hand-off code and chat flags gone in 7-r8 ([#677](https://github.com/viko-nexus/organon/pull/677) to [#679](https://github.com/viko-nexus/organon/pull/679), install-680); live checks in the installed app open |

The owner chose to move the agent runtime into the Rust host now, before the rest of phase 19's
fallback, so the fallback, the handoff and the return to the first provider run entirely in the
host, for every chat, on screen or not (option A of 2026-12-12).

## What the agent runtime is today (commit dda90087c)

| Part | Where | Size (lines, no tests) |
|---|---|---|
| `chat-runtime`: harnesses (ACP client, Claude, Codex, usage limits, turn failures) | [`app/packages/chat-runtime/src/harness`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/chat-runtime/src/harness) | 9,217 |
| `chat-runtime`: sessions, commands, journal, stream, router, projection, replay, db, other | [`app/packages/chat-runtime/src`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/chat-runtime/src) | 5,348 |
| host-service `chat-v3`: ACP catalogue, launch, login, attachments, retention, resume, the `/chat-v3/trpc` and `/chat-v3/sessions/:sessionId/stream` routes | [`app/packages/host-service/src/chat-v3`](https://github.com/viko-nexus/organon/tree/dda90087c/app/packages/host-service/src/chat-v3) | 2,317 |

How each agent ran when this plan was written ([acpCatalogue.ts](https://github.com/viko-nexus/organon/blob/dda90087c/app/packages/host-service/src/chat-v3/acpCatalogue.ts)):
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
- **Stays as it is:** the translators for Claude and Codex stay Node processes; the Rust host
  starts and drives them, as host-service does today. The renderer's chat UI and its calls do not
  change. Chats keep working the same for the owner (D-94).

## How

The Rust front door answers supported chat reads and sends other calls to host-service. Tests
compare the plain-JSON chat tRPC responses with the Node router and exercise WebSocket fallback.
A session is owned by one host from start to end, so a session never moves between hosts
mid-turn.

The steps below are the record of the work, with dates. Node's chat runtime, the switch file
`rust-chat-on`, the `ORGANON_NEXT_*` chat flags and the off files they name are all gone (7-r7,
7-r8, phase 13 R4 and R5); text that says "still in Node", "behind a flag" or "off" gives the
state on its date. The rollback bundles named below were removed in later cleanups (checked
2026-12-31).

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
3. [x] **New sessions in Rust** for the native-ACP agents (OpenCode, Antigravity; Gemini CLI was
   dropped, [D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)): launch,
   prompt, stream, cancel, close, with host-service still serving the others.
   Done 2026-12-30: OpenCode on the switch since 2026-12-17 ([D-106](../product/decisions.md#d-106--2026-12-17--opencode-goes-on-the-rust-switch)), Antigravity since install-646
   ([D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch), [#647](https://github.com/viko-nexus/organon/pull/647)).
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
   - [x] Persist eligible isolated create decisions by `commandId`, 2026-12-13
     ([#310](https://github.com/viko-nexus/organon/pull/310); [hosted fixture run](https://github.com/viko-nexus/organon/actions/runs/49066057956)).
     The [signed merge build](https://github.com/viko-nexus/organon/commit/b04d7e158d5b1b6f151dec0892629dcf72570097)
     was installed at 13:12 WITA after the owner authorized interrupting the sole active chat and
     the terminal gate cleared. Signature, both bundle hashes, local API, Rust chat reads and the
     profile migration passed. The rollback bundle is `~/.organon/install-310/Organon-prev.app`.
     No installed UI or native Antigravity exercise was run; production chat execution stays on Node.
     The front door records Node fallback before forwarding. It commits the Rust receipt with the
     session and journal, and refuses an unresolved receipt instead of retrying on either host.
     The fixture reproduces a second Rust launch before the fix and verifies retries after router
     recreation on both paths. The independent review also found a route-shape bypass. The fixture
     reproduced both directions between a single create and a mixed batch; Node-forwarded creates
     now reserve their receipt before forwarding, and a batch that conflicts with a Rust receipt
     is refused. This does not restore a live ACP process after a restart.
   - [x] Extend ownership to all production create paths, 2026-12-15 (fixture router only; the
     sub-items below). Route plain-JSON tRPC and WebSocket by owner, and check CLI session and
     pane-close paths that call Node directly. Node's in-memory dedupe still cannot prevent a
     second Node session after a Node restart. Define receipt retention and recovery for
     unresolved creates before enabling production. No production session uses the Rust writer
     yet; production routing waits for the cutover.
     - [x] Host tRPC by owner, 2026-12-15 ([#318](https://github.com/viko-nexus/organon/pull/318), PR 1 of 4). In the native-chat
       router, a `/trpc` call whose query or body carries a Rust-owned chat ID, under any field,
       repeated query key or encoding, never reaches Node. A single authenticated `sessions.send`
       or `sessions.close` (the CLI) runs in Rust; anything else, including a mixed batch, gets a
       tRPC 409. A body over 64 MiB gets 413 there. Calls naming no Rust chat are unchanged.
       WebSockets on `/trpc` still go to Node: the only host subscription (`ports`) takes no chat.
       Fixture only; production routing is unchanged.
     - [x] Node refuses every mutation on a Rust-owned chat, 2026-12-15
       ([#319](https://github.com/viko-nexus/organon/pull/319), PR 2 of 4). `createCommands` wraps every chat command but the reads: a command whose input
       names a Rust-owned chat in any `…sessionId` field throws, or rejects when it is typed to
       return a Promise, before it runs. This covers the chat-v3 router, the host `sessions`
       router, the relay tunnel and in-process callers alike. A Node resume that finds a Rust chat
       on the same provider session is refused, and such a chat is never closed as a stopped
       duplicate. `closeScope` needs no guard: Node opens only IDs it mints, and its journal
       refuses Rust IDs, so a Rust chat is never live in Node. No Rust chat exists in production
       yet, so the installed behavior is unchanged.
     - [x] Receipt retention and recovery for unresolved creates, 2026-12-15
       ([#320](https://github.com/viko-nexus/organon/pull/320), PR 3 of 4). Receipts carry `created_at`. A receipt pending for over 10 minutes, past
       the five bounded 15-second launch steps, may be claimed again or sent to Node: the chat row,
       its journal and the Rust receipt are written in one transaction, so a pending receipt never
       has a chat. A more recent pending receipt is still refused, even from another host instance
       on the same database. Receipts older than 7 days are deleted unless they belong to a Rust
       chat that still exists, so a retry of a Node create older than that could start in Rust;
       command IDs are minted per action, so such a retry is not expected. The table exists only
       in the isolated router; the installed app's chat database has none (checked 2026-12-15).
     - [x] Node create dedupe across a Node restart, 2026-12-15
       ([#321](https://github.com/viko-nexus/organon/pull/321), PR 4 of 4). When
       the native-chat router forwards a chat-v3 `createSession` to Node, it keeps the `sessionId`
       and `epoch` Node returns on that create's `node` receipt, per call of a batch. A retry with
       the same command ID, alone or as a batch of one, is answered from the receipt and does not
       reach Node, so a Node restart no longer starts a second chat. A multi-call batch that names
       an answered create gets a 409 rather than a partial answer. A failed create keeps nothing
       and goes to Node again. The forward runs in its own task, so a caller that disconnects does
       not lose the receipt. The review found that Node accepts an upper-case UUID that receipts
       do not, so such a create is refused instead of reaching Node with no receipt. Still open:
       a Node restart between the forward and the answer, or an answer over 2 MiB, keeps no
       receipt, and a receipt goes after 7 days as in PR 3. Fixture only.
     - [x] Host `sessions.create` and `sessions.resume` need no receipt, checked 2026-12-15 ([#322](https://github.com/viko-nexus/organon/pull/322)).
       Both take an optional `commandId`, but no caller sends one: the CLI's
       [create](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/cli/src/commands/sessions/create/command.ts#L50),
       [import](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/cli/src/commands/sessions/import/command.ts#L26),
       [resume](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/cli/src/commands/sessions/resume/command.ts#L18) and
       [send](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/cli/src/commands/sessions/send/command.ts#L26), the desktop's
       [automation dispatcher](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/apps/desktop/src/main/lib/automations/dispatcher.ts#L176) and
       the cloud [host session](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/trpc/src/router/automation/hostSession.ts#L119).
       host-service then [mints a new ID](https://github.com/viko-nexus/organon/blob/d70fd25c83185b28437ce8446498813e15315eb8/app/packages/host-service/src/trpc/router/sessions/session-service.ts#L127)
       per call, so a retry is a new create with or without a Node restart, and a receipt would
       never answer one. `agents.run` takes no command ID. These paths create every chat in Node,
       Antigravity included; each such chat has one owner, Node. Sending their Antigravity
       creates to Rust is part of the production cutover, not of this step.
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
   - [x] Reuse Antigravity environment and agent settings, preserve approvals, and connect the
     journal to the ACP process and live stream. Fall back only before a Rust session is
     accepted; never retry a Rust-owned mutation on Node.
     A gap review on 2026-12-15 found that the desktop's create always falls back to Node, since
     it sends `terminalId` and `rememberSelections` that the native create refuses, and that the
     native turn keeps only text. Planned PRs, one per box:
     - [x] Idle turn limit, 2026-12-15 ([#323](https://github.com/viko-nexus/organon/pull/323)). A turn failed after a fixed 120 seconds,
       even while the agent streamed or a person was deciding an approval, and the failure marked
       the chat dead. Now 120 seconds without a frame from the agent fails the turn; every frame
       for the session restarts the count, a pending approval pauses it, and a cancel still
       allows 5 seconds, however much the agent still streams. Frames for another session do
       not count. Unit tests drive a turn against a stand-in agent with a 300 ms limit; removing
       the reset, the approval pause, the session check or the cancel check fails a test. An
       unanswered approval now holds the turn until the 24-hour prompt bound, as a person may be
       away. Not verified: an agent that dies during an approval while a child of it keeps its
       stdout open would also wait that long.
     - [x] Launch environment as Node builds it, 2026-12-15 ([#324](https://github.com/viko-nexus/organon/pull/324)). The Antigravity child
       now starts from the login shell's environment (`git_env::tool_env`, the same snapshot the
       host's git and `gh` use), without host-service's runtime keys and auth secrets, the host's
       private values (`HOST_SERVICE_SECRET`, `AUTH_TOKEN`, `BROWSER_BRIDGE_SECRET`) and ambient
       Anthropic, Gemini and Google keys. It gets the terminal settings, a UTF-8 `LANG`, the
       workspace, project root, organization and home variables, the agent config's env, and
       `~/.organon/bin` first on `PATH`, in Node's order. Unlike before, other values in the
       user's shell (version managers, proxies, tokens exported in rc files) now reach the agent,
       as they do for Node's chats. Not yet: the zsh `ZDOTDIR` bootstrap and
       `ORGANON_TERMINAL_ID`, which come with the desktop's create fields.
     - [x] Accept the desktop's create fields, 2026-12-15 ([#325](https://github.com/viko-nexus/organon/pull/325)). The native create now
       takes `terminalId` (the child's `ORGANON_TERMINAL_ID`), `agentProfileId` (stored on the
       chat), `modelId`, `effortId`, `modeId` and `rememberSelections`; any other field, such as
       `resume` or `fallbackModeId`, still goes to Node. The start mode is the requested one
       (`accept-edits` when none; `agent-default` sets none). Model, then effort, read from the
       answer that set the model, are set with `set_config_option` and must be confirmed. A
       named pick the agent lacks sends the create to Node before a Rust chat is accepted, where
       Node would warn and run on the agent's default. Remembered picks work as in Node: taken
       picks are saved per agent scope (no plan mode), and a create that names no model or
       effort starts on the remembered ones when the agent offers them. Not yet: Node's fuzzy
       model-ID matching (`startOptionId`), waiting for options that arrive after `session/new`,
       and the remembered mode for interactive creates.
     - [x] Session mode, model and config options in the stream, with `setMode` and
       `setConfigOption`, 2026-12-15 ([#326](https://github.com/viko-nexus/organon/pull/326)). A native chat's first session event carries
       its `configOptions`, `modeId` and `availableModes` in Node's shape (or ACP v1 `modes`), and
       every later session event keeps them, as Node's `emitSession` merges each change into the
       state. `config_option_update` and `current_mode_update` update the state during and
       between turns. `setConfigOption` and `setMode` call the agent, change the state only when
       it takes the change, and remember the pick per agent scope (not plan or `agent-default`).
       Options the agent's answer omits are kept, except effort levels after a model change;
       Node replaces the list. Not yet: settings changes during a turn get a 409.
     - [x] Tool calls in the stream, and approvals linked to their tool call, 2026-12-15
       ([#327](https://github.com/viko-nexus/organon/pull/327)). ACP `tool_call` and `tool_call_update` become `tool_call` items as Node's session
       stream builds them: title, kind, name, status, text and diff content, locations, and raw
       input and output; an item over 1 MiB keeps no body (`bodyOmitted`). A tool call ends the
       open reply segment, so later text is a new message, and a reply item opens with its first
       text, so a turn that starts with a tool shows no empty message. Tool calls still running
       when a turn is canceled or fails end `canceled` or `failed`. An approval is
       `approval:<toolCallId>` with `targetItemId`, `title` and `detail` as in Node; a second
       request for one tool call in a turn gets `approval:<toolCallId>:<n>`. Not yet: image and
       resource content (attachments). Like Node, tool items use the agent's tool call ID, and
       every update is written in full.
     - [x] Thoughts, plans and notices in the stream, 2026-12-15 ([#328](https://github.com/viko-nexus/organon/pull/328)). ACP thought
       chunks become `reasoning` items; a change between thinking and reply text starts a new
       item, and a thought still open at the turn's end is closed there, so the reply writer only
       settles a reply. ACP `plan` and `plan_update` become `plan` items (`plan:<turn>` and
       `plan:<turn>:<planId>`, the first keeping its start time), and `notice` becomes a `notice`
       item; each closes the open text first, as Node's `flush` does. Like Node's wire schemas, a
       plan with an entry lacking content or status, or a notice without a severity, is left out.
       Thinking has its own 1 MiB allowance and is cut there instead of failing the turn. Compaction
       notices followed in step 4 ([#342](https://github.com/viko-nexus/organon/pull/342)).
     - [x] Prompt queue, and batched mutations on a Rust chat run in order, 2026-12-15
       ([#330](https://github.com/viko-nexus/organon/pull/330)). As in Node's live session, a prompt sent during a turn, or behind waiting
       prompts, is written as a `queued` user message under the turn it will start and answered
       `queued: true`; the next one runs when the chat is idle. `updateQueuedPrompt`,
       `removeQueuedPrompt` (written `discarded`), `steerQueuedPrompt` (first in line, and the
       running turn stops for it) and `resumeQueue` work, and `cancelTurn` with `pauseQueue`
       pauses a waiting queue (`queuePaused`). Waiting prompts are discarded when the chat
       closes or fails; at most 64 wait. A batch of calls that all name Rust chats runs in order
       and answers each; a batch that also names another chat, or several calls without
       `batch=1`, runs nothing. Exception since 2026-12-20: a batch of `closeSession` calls over
       Rust and Node chats (closing several tabs at once) sends each close to its chat's host,
       in order; before, every close in it failed with "Couldn't stop the chat". Not yet: `getQueue` for a Rust chat (only the account switch
       reads it) and queueing behind a usage limit.
     - [x] Client capabilities, stderr detail and turn error kinds, 2026-12-15
       ([#331](https://github.com/viko-nexus/organon/pull/331)). `initialize` advertises Node's protocol-1 client capabilities minus what the
       Rust chat cannot answer yet (JetBrains AIR tasks; forms and compaction followed in [#342](https://github.com/viko-nexus/organon/pull/342)): files and
       terminals off, `plan` and `session.notices` on. The agent's stderr is kept per turn
       (last 4000 characters), and a failed turn's `error` carries the agent's words (with an
       error answer's `data.details`), a `kind` named as Node's `classifyTurnFailure` names it
       (an agent that exited without answering is `crashed`, as `acp agent closed` with no
       exit code; code -32000 is `auth`, -32002 `session_lost`), the
       stderr as `detail`, and `loginCommand: "agy"` for `auth`. A failed turn that
       keeps the chat open, refusals, usage limits and the error notice followed in step 5.
     - [x] Memory `_meta`, 2026-12-15
       ([#332](https://github.com/viko-nexus/organon/pull/332)). A Rust chat starts with the owner's
       memory (D-89) as Node's does: `session/new` carries
       `_meta.antigravity.systemPrompt.append` with the same block `promptBlock` builds
       (global, then the workspace's project), read from `<app home>/memory` at each start.
       Entries pass the same safety gate (`threat-patterns.ts`, ported with Node's tests;
       `forget_rules` checks its lookbehind by hand). What cannot be read leaves the chat
       without memory, as `memoryPromptFor` does. Writes stay with host-service. Not yet: the
       memory on resume, which the Rust chat does not do yet.
     - [x] Settle Rust turns left running when the host stopped, 2026-12-16
       ([#333](https://github.com/viko-nexus/organon/pull/333)).
       When the native router starts, each Rust chat that `chat.db` still shows as starting,
       running or awaiting input is settled as Node's `settleAllStranded` settles Node chats:
       running tool calls are canceled, pending approvals go stale, running turns are
       interrupted with `host_stopped`, and the chat is idle. Prompts still queued are
       discarded, as a live Rust chat discards them when it ends. Node chats are left to Node.
       Changed in step 6: queued prompts now stay queued for the chat that resumes this one.
   - [x] Verify the isolated front-door path, 2026-12-12 ([#288](https://github.com/viko-nexus/organon/pull/288)).
     The fixture passed two prompts, reconnect from a durable cursor, cancel, close, duplicate
     request handling, unauthorized WebSocket rejection, and Node fallback. The signed build
     was installed and reopened by LaunchServices at 20:02 WITA. At 20:04, both bundle hashes
     matched, one window was visible, and the desktop API and Rust chat list returned HTTP 200.
     The previous bundle remains available for rollback. The native path stays disabled in production.
     Local fixture follow-up, 2026-12-13: an eligible saved Antigravity config reaches the child
     and its ID is recorded; missing or mismatched configs fall back to Node before spawn. Closed
     `getItems` history replays pending/answered/stale approvals with stable IDs and no grant on
     cancellation. An overlapping request does not displace the active approval. A locally
     cancelled turn remains interrupted even if ACP returns `end_turn` (regression: `completed`
     before the fix). Twenty Rust front-door tests and four Node account-resolution tests passed;
     strict Clippy and Rust formatting checks passed. The live test ran separately. This is not full
     launch or approval parity, and it does not activate production routing.
   - [x] **Antigravity live gate before cutover**, 2026-12-15. Track the checks separately:
     - [x] Two real turns with a reconnect between them, 2026-12-13, with Gemini API-key
       authentication and Gemini 3.8 Flash. See the [live smoke evidence](#antigravity-verification-without-blocking-on-quota).
     - [x] Cancel a live Antigravity turn and verify it stays interrupted, 2026-12-15
       ([#317](https://github.com/viko-nexus/organon/pull/317)). The live harness starts a third
       synthetic turn and cancels after its first text delta. The owner's terminal run passed in
       40.70 seconds with Gemini 3.6 Flash: both fixed replies completed and the third turn settled
       as `interrupted`. The local ACP log (`acp-server-20261215_160552-36318.log`, lines 60–87)
       shows the model change, three prompts, and `session/cancel` at 16:06:32. Earlier runs that
       day failed before the cancel step: Gemini 3.8 Flash returned HTTP 503 (high demand), and one
       3.6 Flash turn gave no reply or logged error within 50 seconds, so turns now get 120 seconds.
     - [x] Verify pre-ownership fallback with the actual Node host, 2026-12-13. The installed
       [#310](https://github.com/viko-nexus/organon/pull/310) host-service ran with a disposable home,
       port and database. The isolated Rust front door forwarded two copies of one create command
       to Node; Node returned the same session ID and closed that one session. No Rust session row
       was created. The disposable host stopped and its database was removed. This does not test
       Node's command dedupe across a Node restart.
     Production launch parity, full approval parity, and direct CLI/pane-close routing remain
     open; the desktop still uses the Node runtime.
   - [x] **OpenCode:** verify its ACP launch, turns, approval, resume, and fallback before enabling it,
     2026-12-16 ([#334](https://github.com/viko-nexus/organon/pull/334)). The native router now takes a list of agents, each with
     Node's harness entry: Antigravity keeps its `accept-edits` start mode, memory `_meta`,
     saved configurations and API-key test path; OpenCode (`opencode acp`, Node's floor 1.15.5)
     starts with no start mode and no memory, as in Node, and its login is `opencode auth login`.
     A create for an agent the router does not start, or an OpenCode create naming a saved
     configuration, goes to Node before launch. Live, with OpenCode 1.19.6 installed only in a
     scratch folder with its own home (no account; its free models answer anonymously):
     `initialize` reports protocol 1, `loadSession` and `resume`; `session/new` offers model and
     `mode` (`build`, `plan`) options. Through the native routes
     (`real_opencode_turns_approval_and_cancel_through_native_routes`, 15.4 s) two turns
     completed, an edit that asked first was refused and no file was written, and a long turn
     cancelled after 3 s settled `interrupted`. Direct probes cancelled during thinking and
     during text and got `cancelled` at once; one earlier probe that cancelled at a fixed 6 s
     got no answer within 60 s, with a reader that may have blocked, so that run proves
     nothing either way. Resume passed later, in step 6
     ([#337](https://github.com/viko-nexus/organon/pull/337)). OpenCode
     is not installed on this Mac, so production keeps it on Node.
   - [x] **Production cutover behind a switch** (owner approved the plan 2026-12-16). Done
     2026-12-30: all five agents were on the switch, and step 7-r8a ([#678](https://github.com/viko-nexus/organon/pull/678)) then removed the
     switch, so every chat runs in Rust.
     - [x] Wiring, switch off by default, 2026-12-16
       ([#335](https://github.com/viko-nexus/organon/pull/335)). The installed front
       door serves the plain router unless `~/.organon/rust-chat-on` exists when it starts, or a
       Rust chat does;
       with it, new Antigravity chats run in the Rust host. The native router now serves every
       registered workspace: a create runs in the workspace it names (an unknown one goes to
       Node before launch), and the CLI's `sessions.send` and `sessions.close` reach a Rust
       chat only under its own workspace. A bare `agy` is resolved as Node's
       `resolveAgentCli` resolves it: Organon's wrapper in `~/.organon/bin` first, else the
       first on the login shell's `PATH`, refused below 1.5.13. Production uses the agent's
       own login; no API key.
     - [x] Install and verify the build with the switch off, 2026-12-16
       ([#335](https://github.com/viko-nexus/organon/pull/335) merge `6ac27b6f7`). The owner
       authorized closing one idle terminal shell and interrupting one running Claude chat. The
       candidate's signature, privacy scan and hashes passed; it was installed at 01:07 WITA,
       and the installed signature, both bundle hashes, the desktop API, the Rust chat read and
       the profile migration passed, with `~/.organon/rust-chat-on` absent. The installed UI
       was not checked. Rollback bundle: `~/.organon/install-335/Organon-prev.app`.
     - [x] A Rust chat reports to the sidebar, 2026-12-16 ([#340](https://github.com/viko-nexus/organon/pull/340)). The Rust host sends each
       chat's start, state, replies, queue length and end over the front-door bridge, and
       host-service's own `createChatAgentBridge` turns them into the same status, notification and
       account its chats get. Lists refresh on a new title or state. Not yet: the port hints it
       reads from streamed text.
     - [x] Install and verify the build with the sidebar status, 2026-12-16 07:39 WITA
       ([#340](https://github.com/viko-nexus/organon/pull/340) merge `8362acb8aa`, switch off).
       Signature, both bundle hashes, the desktop API, the chat read and the profile migration
       passed. The installed UI was not checked.
     - [x] Install and verify the build with step 4's gaps closed, 2026-12-16 11:25 WITA
       ([#344](https://github.com/viko-nexus/organon/pull/344) merge `8eb0c9071b`, switch off).
       The same checks passed; the installed UI was not checked. Rollback bundle:
       `~/.organon/install-344/Organon-prev.app`.
     - [x] Install and verify the build with Claude's desktop fixes, 2026-12-16 13:04 WITA
       ([#347](https://github.com/viko-nexus/organon/pull/347) merge `2d115d5b12`, switch off). The same checks passed; the installed UI was not
       checked. Rollback bundle: `~/.organon/install-347/Organon-prev.app`.
     - [x] The memory review follows Rust chats, 2026-12-16 ([#341](https://github.com/viko-nexus/organon/pull/341)). The Rust host counts delivered
       prompts and, on every tenth, asks host-service over the front-door bridge to review the
       chat. host-service's own reviewer reads it and updates the memory, one review at a time
       as before; the Rust host writes the count-only notice in the chat.
     - [x] Before turning the switch on: a live subscription-login Antigravity check through
       the native routes, with a resume after a restart
       (`real_antigravity_remembers_its_conversation_after_a_restart`). Partly done 2026-12-16
       ([#341](https://github.com/viko-nexus/organon/pull/341)): sign-in, `session/new`, the model pick and `session/load` in a new process work on
       the subscription. A real answer waits for the weekly quota (2026-12-19T04:32:58Z).
       - 2026-12-24: not run. The weekly quota reads 0 until 2026-12-29 21:23 WITA, so Antigravity
         stays off the switch and its docs PR ([#501](https://github.com/viko-nexus/organon/pull/501),
         D-116 draft) stays a draft. Codex went on first.
       - Found: "Authentication required" came from our own API-key smoke runs. `agy acp` keeps the
         last method in `~/.gemini/antigravity-cli/cache/acp-auth-state.json`, so after a key run
         every client without the key is refused, Node's chats too. ACP `authenticate` with
         `oauth-personal` selected the account again without a browser. Do this after a key run.
       - Found and fixed: a prompt the quota refuses ends as a finished turn whose text is the
         notice. The Rust host now fails it as a usage limit with its reset time, so the queue
         waits. Node still shows it as an answer.
       - **Done 2026-12-30**, with the owner's yes to spend a few turns of real quota (weekly
         98% left before, 90% after; resets 2027-01-05). `agy` 1.6.4 for the harness, 1.6.5 for the
         dev app; login `oauth-personal` throughout, no API key.
         1. Harness: `real_antigravity_remembers_its_conversation_after_a_restart` passed in 16.09 s.
         2. Dev app (main [`cdabd02c07`](https://github.com/viko-nexus/organon/commit/cdabd02c07)), own data and ports, `agy` alone in its `rust-chat-on`, model
            Gemini Helium: a code word answered; in "Ask for approval" an edit approved once and
            refused once (file unchanged); Stop 4 s into a reply stayed stopped; after quitting and
            reopening, the same chat named the code word. The create receipt says `owner=rust`
            (`rust:` session IDs, same `agy` conversation across the resume).
         - Found: `agy` keeps its login in the macOS Keychain, so a dev app with a throwaway HOME
           is not signed in. The owner allowed only `agy` to run with the real HOME, through a
           wrapper; the rest of the dev app kept the throwaway HOME and the fake `security`.
         - Found: a Rust launch that fails (here: `agy` not signed in) hands the create to Node
           without a word in the log. It now logs why ([#646](https://github.com/viko-nexus/organon/pull/646)).
         - Seen, not fixed: New Workspace shows "Approve edits" while the `agy` chat opens in
           "Accept edits".
         - Evidence: QA's run record on this Mac (`~/.organon/evidence/agy-live-20261230/`, not in git).
   - [x] Antigravity on the switch, 2026-12-30, with the owner's yes
     ([D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)): the file reads
     `claude 9router opencode codex agy`, written by install-646's installer as it quits the app,
     and put back if the install rolls back.
   - **Gemini CLI — dropped 2026-12-17 ([D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)).** The spike's `session/new`
     was rejected for the available account. This is not the Antigravity Gemini API-key path.
4. [x] **Claude and Codex** through their translators. Done: Claude on the switch 2026-12-16, Codex
   verified live and on the switch 2026-12-24 ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)). Pi was built too, and dropped ([D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)).
   - [x] Launch and chat, switch off by default, 2026-12-16 ([#338](https://github.com/viko-nexus/organon/pull/338)). The Rust host starts
     each npm translator with Electron's own Node, whose path and `node_modules` the desktop now
     passes, and gives it the CLI's path, the account chosen in Usage (or a saved configuration's
     own), and the owner's instructions and memory where the agent reads them. Chats start in the
     agent's full-access mode, as in Node. Several permission requests can wait at once; a second
     one used to be cancelled. An auth failure names the sign-in command for the chat's account.
   - [x] `~/.organon/rust-chat-on` now names the agents that run in Rust (`agy`, `opencode`,
     `claude`, `codex`). An empty file still means Antigravity only.
   - [x] Claude verified live, 2026-12-16: through the installed app's Node and translator, on this
     Mac's login, Haiku named a code word after a restart (25.7 s).
   - [x] Claude checked through the desktop UI, 2026-12-16 ([#347](https://github.com/viko-nexus/organon/pull/347)): a dev app with its own data, the
     Rust host in front and Claude Haiku 5.5. Passed: streamed replies, tool calls, approvals, forms,
     plan mode, an image, the queue, steering, Stop, background commands and sub-agents, edit and
     fork, slash commands, model switch, status dots, and resume after a restart. A Node Claude chat
     went on in Node with the switch on. Not checked: the usage-limit card and a fork into a new
     worktree.
     - Found and fixed: after each turn the desktop asks for the turn's changes and the chat in one
       request. Node answered both, and said the Rust chat was not running, so the pane reopened it
       until it gave up. Each host now answers its own part.
     - Found and fixed: a Rust host that crashed stayed away until the app restarted. The desktop
       now starts it again, unless it ran for less than a minute.
     - Found and fixed: quitting during a reply lost what Claude had said. The host now keeps it and
       marks the turn as stopped, as Node does, and Resume goes on from it.
     - Found and fixed: closing a chat stopped only the translator, so the Claude CLI behind it
       worked on alone to the end of its turn. Each agent now has its own process group, which ends
       with it.
     - Found and fixed: removing the switch file left Rust chats closed. It now decides only where
       new chats run (D-102).
     - Found in both hosts and fixed on 2026-12-16 ([#349](https://github.com/viko-nexus/organon/pull/349)): the card that asks
       to approve a plan did not show the plan.
   - [x] Claude on the switch, 2026-12-16 13:10 WITA, with the owner's yes. After the restart the
     front door reported `claude-acp`, and the desktop API and the chat read passed. No chat has
     been run in the installed app yet. Chats made before stay in Node.
   - [x] Codex verified live, 2026-12-24 21:55 to 22:15 WITA, by QA with the plan below. Evidence:
     QA's run record on this Mac (`~/.organon/e2e-ui-followup-evidence/codex-live-2026-12-24/`, not in git).
     On 2026-12-16 it launched, opened a session and took the prompt, then answered that the
     account's usage limit lasted until 2026-12-22 01:52.
     - Quota, read from the Usage reader's endpoint without a prompt: 20% of the 30-day window used
       before, 21% after.
     - Harness: `real_codex_remembers_its_conversation_after_a_restart` passed (1 passed, 16.83 s),
       `codex-acp` 2.1.0, `codex` 0.171.0. It ran on the shell's Node 22, not Electron's.
     - Desktop, a dev app with its own data, `codex` alone in its `rust-chat-on`, the Rust host
       through `ORGANON_DEV_FRONT_DOOR`, the translator on Electron's Node and the login's default
       model: a reply, an approval card in "Ask for approval" (allowed once, file written), Stop
       during a reply (turn interrupted), Enter while a turn ran queued the message, Steer cut the
       turn and went on in the same turn, and after quit and reopen the agent named the code word
       (HERON). Read-only, `chat.db` showed both chats owned by Rust on `codex-acp`, the same agent
       session before and after the restart.
     - Keychain: every query went to a fake `security`; no real Keychain access and no prompt.
     - Side note: Node's host-service also called `codex exec` 5 times in the check (one workspace
       name, four next-message suggestions). Prompt suggestions and workspace-name generation spend
       Codex quota too, whichever host runs the chat.
     - **Live-check plan, 2026-12-24** (the owner allowed a few short turns of real quota). Run by
       QA after Antigravity's, in this order. Both checks use the owner's own Codex login
       (`~/.codex`), read by the agent, and touch neither the installed app's data nor its
       `~/.organon/rust-chat-on`.
       1. Quota first, no prompt: the Codex rows of Usage in the installed app show the login open.
          Without headroom, stop.
       2. Harness, 2 turns: `TEST_TRANSLATOR_NODE=<Electron's Node> TEST_TRANSLATOR_MODULES=<app
          node_modules> cargo test --locked -p organon-next-host --test front_door
          real_codex_remembers_its_conversation_after_a_restart -- --ignored --exact`, as Claude's
          ran (scratch `host.db`, `chat.db` and workspace; `codex-acp` 2.1.0, `codex` 0.171.0). It
          closes this box and step 6's Codex resume box. It runs on the login's default model.
       3. Desktop, about 4 short turns, as Claude's check in [#347](https://github.com/viko-nexus/organon/pull/347):
          a dev app with its own data, its own API port, the Rust host through
          `ORGANON_DEV_FRONT_DOOR`, and `codex` alone in that folder's `rust-chat-on`. One chat: a
          reply, an approval in the mode that asks, Stop during a reply, a steer while a turn runs,
          then quit and reopen the dev app and ask for the code word (resume).
       - Stays open, not a blocker: a move to the real Codex and back (step 5) needs a real limit
         or provider error, and Codex's sub-agents and background work need longer turns.
       - Risks: the turns spend the owner's Codex quota; the agent writes its own session files
         under `~/.codex/sessions`; a dev app that starts the Rust usage readers may ask for the
         Keychain, so run it with the owner present.
       - Then the switch file adds `codex` (after `agy` if that went on first), and the installer's
         two checks of it name the same agents, in that order
         ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)).
   - [x] Codex on the switch, 2026-12-24, with the owner's yes
     ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)). Antigravity
     was not on first, so the file names `claude 9router opencode codex`. In effect since install-503
     (2026-12-25 00:59, main [`6a92a8e339`](https://github.com/viko-nexus/organon/commit/6a92a8e339ae197d3cb8cc93d0a9559329382e44)):
     the installer checked the switch, the signature, bundle hashes, local API and a Rust chat read.
   - [x] Before Claude or Codex go on the switch, what Node still does for them and Rust does not.
     Closed 2026-12-17: every part below is done, and the three small ones left out are a box in step 7.
     Roles and gateway configurations such as 9Router stayed with Node until step 6a and [#353](https://github.com/viko-nexus/organon/pull/353).
     - [x] Questions with a form (`elicitation`), 2026-12-16 ([#342](https://github.com/viko-nexus/organon/pull/342)). The answer is checked against
       the form before it is sent. A question the agent withdraws closes.
     - [x] Steering a running turn, 2026-12-16 ([#342](https://github.com/viko-nexus/organon/pull/342)). A message goes to the agent through
       `_session/steering`; one it does not take waits in the queue ahead of later prompts. When
       codex-acp starts a turn of its own for it, the Rust host stops that turn and runs the
       message as a normal one. Messages wait while the agent compacts, and the chat shows the
       compaction.
     - [x] Turn checkpoints, 2026-12-16 ([#342](https://github.com/viko-nexus/organon/pull/342)). host-service takes the snapshots, asked over the
       front-door bridge, so the changes card and Undo work, after a resume too. This follows the
       desktop's snapshot setting, which is off by default.
     - [x] Rewind and fork, 2026-12-16 ([#343](https://github.com/viko-nexus/organon/pull/343)). An edited message opens a chat with the history
       before it. Claude and Codex go on from their own copy of the conversation, cut there
       (`session/fork`); any other agent gets the conversation in a hidden part of the prompt.
     - [x] Sub-agents, background tasks, and the turns an agent starts by itself, 2026-12-16
       ([#344](https://github.com/viko-nexus/organon/pull/344)). A sub-agent has its own item with its messages and tool calls in
       it, goes on after the turn that started it, and can ask a person at any time. Tasks are
       listed and can be stopped. The agent's reply to finished work goes on in the turn that
       started it; a wakeup gets its own. What the agent reports between turns is kept.
       - Found and fixed: a turn failed, and its chat with it, after 120 seconds without a frame,
         which a long silent build reaches. The limit no longer counts while a tool call, a
         sub-agent or a compaction runs.
       - Claude verified live, 2026-12-16 (Haiku): a sub-agent and a command outlived their turn,
         the sub-agent's command showed inside it, and Claude's reply went on in the same turn
         (`real_claude_replies_when_its_background_work_ends`). Codex is not, nor the desktop view.
     - [x] Pi: a permission option without a `kind` is shown, with the kind read from its label, as
       in Node, 2026-12-16 ([#344](https://github.com/viko-nexus/organon/pull/344)).
5. [x] **Usage limits, turn failures and handoffs** in Rust; phase 19's fallback steps 2 to 5 are
   built here. Built and installed ([#339](https://github.com/viko-nexus/organon/pull/339), [#350](https://github.com/viko-nexus/organon/pull/350), [#656](https://github.com/viko-nexus/organon/pull/656)); the live Codex move below
   stays open, not verified.
   - [x] Usage limits and failed turns, as Node has them, 2026-12-16 ([#339](https://github.com/viko-nexus/organon/pull/339)). A limit is
     read from Claude's rate-limit report, the reply, or the error, and shown with its reset time
     and model. What waits in the queue stays until the person resumes it, or 30 seconds after the
     reset when they asked for that. A turn the agent answered with an error no longer ends the
     chat; a refusal ends the turn with a notice. The turn shows its tokens, context use and cost.
     Codex's real refusal on this Mac is recognised as a usage limit.
   - [x] Found on the way, 2026-12-16 ([#339](https://github.com/viko-nexus/organon/pull/339)): chat titles, the `/` command menu, the pane a
     running chat is in, and `getQueue`, which an account switch needs to keep waiting prompts.
   - [x] The move to another provider runs in the host, for every Rust chat, on screen or not (D-91),
     2026-12-16 ([#350](https://github.com/viko-nexus/organon/pull/350)). The owner asked for it before Codex is on the switch.
     - [x] Order: the agent's own backups, else the default agent's. The desktop copies its saved
       provider list to the default agent once (`agentProfiles.seedDefault`).
     - [x] Which backups can run: host-service's `usage.quota` names the signed-in logins and their
       quota. The first usable entry of the order wins, as in OpenBot.
     - [x] The account belongs to the chat: only the moved chat starts on the other login.
     - [x] The move: a limit or a provider error (rate limit, sign-in, billing, 5xx, timeout) moves
       the chat with its history, a hidden handoff for another agent, and the waiting prompts. An
       entry that failed is skipped for 10 minutes, and each entry gets one try per message. A
       broken internet connection moves nothing, nor does an error while background work runs.
     - [x] The way back: the next message after the reset goes to the provider the chat left, once
       its usage says it is open. Never with more access than the chat has at that moment.
     - [x] The pane follows a chat that moved, also when it was closed or in the background, and no
       longer moves Rust chats itself.
     - Codex and 9Router (until each is on the switch; 9Router since [#353](https://github.com/viko-nexus/organon/pull/353)) run in Node, so the host opens those chats
       through host-service. They do not come back by themselves, and for another Codex login the
       default login changes, as before.
     - Checked with scripted agents in `native_chats_move_along_their_backups_and_back`, and in the
       dev app with a stand-in for Antigravity and the real Claude: a move on screen and one with
       another tab in front.
   - [x] Live, in the installed app: a real usage limit, and the move to another Claude login and to
     9Router. Read from the app's `chat.db` on 2026-12-17.
     - 2026-12-17 00:25 WITA: a chat hit the five-hour limit on one Claude login. The host moved it to
       the second login and then to the third, which were at their limit too, and then to 9Router, in
       10 seconds. It kept its history, and its next turn there completed at 00:28.
     - The same minute a chat in another workspace moved from Claude to 9Router and went on.
     - On 2026-12-16 19:27 WITA a limit moved a Rust chat to 9Router while that still ran in Node.
     - Not seen: an answer from the second Claude login, since it was at its limit as well.
   - [ ] Live: a move to the real Codex (after 2026-12-22), and the way back. Nobody has written in a
     moved chat since its reset, and the way back starts with the next message.
     - 2026-12-30, dev app with a fake Claude at its limit and the real Codex as its only backup
       (only `codex` on the owner's login): the move to Codex kept the history ("Usage limit
       reached. Switched to Codex"). The real Codex refused: the owner's Codex account is at its
       own limit until 2027-01-21 01:53 WITA, so no Codex answer was seen and no quota was spent.
     - Found and fixed: a chat whose backup is itself at its limit never went home, because the way
       back waited for no limit and an empty queue and was checked only on a new message. Now it
       goes home with what waits, on the next message and when the home reset passes ([#656](https://github.com/viko-nexus/organon/pull/656)).
     - Still open: a real Codex answer and the way back from it, after 2027-01-21. Not verified as of
       2026-12-31.
6. [x] **Memory and instruction injection, attachments, retention, resume after an update.**
   Verify resume for each supported provider; this is also the open resume check from [phase 14](phase-14-owner-review-2026-12-01.md).
   Done 2026-12-30: resume verified live for OpenCode, Claude, Codex and Antigravity (below).
   - [x] Memory on `session/new` ([#332](https://github.com/viko-nexus/organon/pull/332)) and on
     `session/load` ([#337](https://github.com/viko-nexus/organon/pull/337)).
   - [x] **Resume**, 2026-12-16 ([#337](https://github.com/viko-nexus/organon/pull/337)). The desktop already reopens a stopped chat with
     `createSession` and `resume`. When a Rust chat holds that agent session, the Rust host opens
     it with `session/load`; Node never gets it, and reports why when it fails. As in Node, the
     conversation goes on in a new chat that takes over the pane. Its journal is copied from the
     stopped chat, so approvals, plans and notices stay, and the agent's replay is not added
     again. The model, effort and mode are kept where the agent still offers them. Prompts still
     queued when the host stopped now stay queued, paused, until the person resumes them
     (without hidden context, which the transcript does not keep; Node loses it too). An
     agent that no longer has the session starts an empty one and the chat says so.
   - [x] Resume verified live for OpenCode 1.19.6, 2026-12-16: after a restart the agent named the
     code word from the turn before (`real_opencode_remembers_its_conversation_after_a_restart`,
     15 s, free model, scratch home).
   - [x] Resume verified live for Claude in the installed app, 2026-12-17: Organon was reopened for the
     install of 09:02 WITA, and a chat of that morning went on in Rust on the same agent session; its
     next turn completed at 09:39.
   - [x] Resume verified live for Codex, 2026-12-24: after a restart the agent named the code word,
     in the harness (`real_codex_remembers_its_conversation_after_a_restart`, 16.83 s) and in a dev
     app (HERON), on the same agent session. Evidence: QA's run record on this Mac (`~/.organon/e2e-ui-followup-evidence/codex-live-2026-12-24/`, not in git).
   - [x] Resume verified live for Antigravity, 2026-12-30: after a restart the agent named the code
     word, in the harness (16.09 s) and in a dev app (TANGERINE-47), on the same `agy` conversation.
     Evidence in the Antigravity live-check box of step 3.
   - [x] Attachments, 2026-12-16 ([#337](https://github.com/viko-nexus/organon/pull/337)). A prompt may carry hidden text, images (inline
     when the agent takes them and they fit an ACP frame, else as a link) and other files (as
     links), read from this host's store. One that cannot be read is named in a notice.
   - [x] Retention, 2026-12-16 ([#337](https://github.com/viko-nexus/organon/pull/337)). Rust chats past the owner's chat retention are
     deleted a minute after start and then daily, as host-service deletes its own. The deleted
     text is overwritten (`secure_delete`) instead of rewriting the shared file.
   - [x] Continue a turn an update or restart cut off, 2026-12-16 ([#352](https://github.com/viko-nexus/organon/pull/352)). Such chats join Node's in
     the "Resume N chats?" prompt at launch. Resume sends "Continue where you left off." and then
     what was queued; "Keep paused" is remembered. A chat someone already wrote in is left alone,
     and one whose queue a person paused is not offered. Checked in a test app with the real Claude.
   - [x] `sessions.send` from the CLI to a stopped Rust chat starts its agent again, 2026-12-16
     ([#352](https://github.com/viko-nexus/organon/pull/352)). An older ID of the chat leads to its newest copy, for `sessions.close` too.
   - Instructions: Node gives them to Claude only, so they come with Claude in step 4, and an
     agent's own in step 6a.
6a. [x] **Agents take effect in chats (phase 19 step 8 rest, D-98):** an agent's Instructions
   and Rules (permissions) go into its chats; the phase 4 roles become agents (name, title,
   instructions from `agents/<role>.md`, rules from `roles/<role>.settings.json`); the Deployer's
   stop-for-a-yes applies in chat too; then the role rows under the Claude provider are removed.
   Done 2026-12-16 ([#351](https://github.com/viko-nexus/organon/pull/351)).
   - **In chats, in both hosts.** Claude reads the instructions and the rules
     when a chat starts or reopens, so a change applies from then on. Codex and Antigravity read the instructions, but
     cannot keep single rules: an agent with rules starts there in the mode that asks, and the
     chat does not start when the agent refuses that mode. OpenCode and Pi have neither, so they
     refuse an agent with rules ([D-104](../product/decisions.md#d-104--2026-12-16--an-agents-rules-hold-in-every-chat-or-the-chat-does-not-start)).
   - **Roles become agents once, at host start.** Each role fills the empty Instructions and Rules
     of the agent with its name or title, or becomes a new agent; then its rows go. The role files
     and the `host_roles` table stay. A role whose files cannot be read keeps its hidden rows and
     is tried again at the next start. The skills and memory scope in an agent file's header do
     not carry over: skills come with [phase 19 part C](phase-19-openbot-agents-and-fallback.md#c-skills).
   - **Settings › Agents and the chat's agent panel** edit both, with Save and Cancel. A line that
     is not a Claude rule is refused, because Claude would silently ignore it.
   - **Checked 2026-12-16** in a test app with a copy of the owner's role and agent rows and the
     real Claude, in a Rust chat in Full access: the migration filled Product, Business and Developer,
     created Tester and Deployer, and left no role rows; the Deployer asked before
     `gh pr merge 999`, ran nothing after a No, and followed instructions saved in the panel.
     The same question came again in that chat after it was closed and opened from the history, and
     a switch to Codex kept the Deployer.
     Not checked live: an agent with rules at work on Codex or Antigravity (quota), and on 9Router.
   - **The independent review** found that a reopened or switched chat lost its agent, and with it the
     rules; fixed in the same PR, with a test for each path.
7. [x] **host-service's `chat-v3` retires**; phase 13's milestone B then needs no TypeScript agent
   runtime. Done 2026-12-30 in 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673), install-674) and 7-r8 (install-680). Milestone B
   was dropped ([D-130](../product/decisions.md#d-130--2026-12-30--host-service-retires-in-one-install)). The live checks in the installed app below stay open, not verified.
   - [x] The rest of the app reaches Rust chats, 2026-12-16 ([#352](https://github.com/viko-nexus/organon/pull/352)). Diff comments, page watch and
     `terminal.send` were refused ("owned by the Rust host") since Claude moved to Rust.
     host-service now sends them through the front door. Checked in a test app with the real Claude.
   - [x] An agent no pane has shown for ten minutes is stopped, as Node does, 2026-12-16 ([#352](https://github.com/viko-nexus/organon/pull/352)). The
     chat stays open, and its pane or `sessions.send` starts it again. Seen live in the test app:
     the real Claude stopped ten minutes after its pane closed, and opening the workspace started it
     again with its history.
   - [x] Claude chats on 9Router and other gateways run in Rust, 2026-12-16 ([#353](https://github.com/viko-nexus/organon/pull/353)): the gateway's
     model list, the Keychain key of a custom provider (D-96), and moves to and from 9Router, whose
     models are backups of their own. Off until `rust-chat-on` says `claude 9router`.
     - Checked in a test app with the real Claude CLI against a stand-in gateway: its models, the
       picked model and the configured token reached it, and the turn finished.
     - Not checked live: the owner's 9Router with its accounts, and a custom provider's Keychain key.
   - [x] `9router` on the switch, 2026-12-16 19:59 WITA, with the owner's yes
     ([D-105](../product/decisions.md#d-105--2026-12-16--rust-takes-over-the-chats-node-made-9router-goes-on)).
     - Why it matters: by 19:12 WITA that day, six hours after Claude went on the switch, the
       installed app had run no Rust chat. The day's new Claude conversations were on 9Router, and
       the others went on from chats made before, which stayed in Node.
   - [x] A live turn on the owner's 9Router, 2026-12-16 21:23 WITA: read in the installed app's `chat.db`,
     a chat on the owner's 9Router configuration ran in Rust and its turn completed.
   - [x] A stopped chat Node made goes on in Rust when a pane opens it, 2026-12-16 ([#356](https://github.com/viko-nexus/organon/pull/356), D-105).
     Node keeps it while it runs there, while prompts a restart cut off wait in it, and when Rust
     cannot open it. Covered by a fixture test. The independent review found two ways to lose
     prompts or start two agents on one conversation right after a restart; both fixed before merge.
     Installed 2026-12-16 21:17 WITA: signature, hashes, local API and chat list checked, the UI not.
   - [x] The same with a real Claude chat of the owner, in the installed app, 2026-12-16 21:21 WITA: the
     chat Node had run until 19:59 went on in Rust on the same agent session, Node's rows on it are
     closed, and its next turn completed.
   - [x] The chats host-service starts itself run in Rust, 2026-12-16 ([#357](https://github.com/viko-nexus/organon/pull/357)): the CLI's
     `sessions create`, and the chat runs of `agents.run` and automations. host-service asks the
     front door first and starts the chat in Node only when that declines. A later run goes on in
     the Rust chat while it runs. `sessions.get`, `read`, `list`, `resume` and `panes.newTab` answer
     for Rust chats. Covered by fixture tests.
     - Archiving a workspace, and `panes close` in the CLI, now stop its Rust chats too.
     - The independent review found that a chat reopened under another account went back to the old
       one at its next reopen; fixed before merge, with the gaps in closing above.
   - [ ] A real `organon sessions create` and an automation run, in the installed app. Not verified as of 2026-12-31.
   - [x] A conversation the agent had outside Organon opens in Rust, 2026-12-16 ([#358](https://github.com/viko-nexus/organon/pull/358)), from the
     chat history picker and `organon sessions import`. What the agent replays as it opens it becomes
     the chat's history: a turn for each message of the person. Node still opens it when Rust cannot.
     Images in old messages are not shown.
     - Checked with the real Claude agent on two conversations of our own tests, one with a
       sub-agent (`real_claude_opens_a_conversation_from_outside`, 2026-12-16); it uses no quota.
     - The independent review found that sub-agents were missing from the history, and that opening
       one conversation twice at once failed; both fixed before merge.
   - [x] The history picker's list of those conversations comes from Rust, 2026-12-16 ([#359](https://github.com/viko-nexus/organon/pull/359))
     (`discoverSessions`). It starts the agent, asks `session/list` for the workspace's folder and
     opens no conversation. Node still answers for agents that are not on the switch, and when Rust
     cannot list. Checked with the real Claude agent in the same test as the import.
   - [ ] A real import, in the installed app, picked from the history list. Not verified as of 2026-12-31.
   - [x] The front door answers tRPC requests that come without a stream, 2026-12-16 ([#360](https://github.com/viko-nexus/organon/pull/360)). The CLI
     (`httpBatchLink`) asks that way, so until now every host call of an `organon` command went to
     Node, also for procedures Rust has. A request that also needs Node goes there whole. This comes
     before `sessions.*` in Rust, which mostly the CLI calls. A plain `health.check` stays with Node: the
     CLI and the desktop ask with it whether Node still answers (found in review).
   - [x] `sessions.list`, `sessions.get` and `sessions.read` answer in Rust, 2026-12-16 ([#361](https://github.com/viko-nexus/organon/pull/361)), from the
     same code as the chat page's reads. An unknown chat or workspace is still Node's to refuse.
   - [x] #357 to #361 installed together 2026-12-16 22:46 WITA (commit `613ee27dae`): signature, bundle
     hashes, local API and chat list checked. Then, read only and with the CLI's kind of request:
     - 428 `sessions.list`, `get` and `read` calls over 42 workspaces and 193 chats, each asked of
       Rust and of Node. `/next/stats` counted them in Rust, and the answers were equal but for two
       fields Node cannot know of a Rust chat: its terminal while it runs, and `movedTo`.
     - The outside conversations of four workspaces: the same lists from both, in 0.3 to 0.4 s.
   - [ ] The `organon` command itself, from a terminal in the app; outside one it asks for a login. Not verified as of 2026-12-31.
   - [x] Turn snapshots, the changes card and Undo of Rust chats run in Rust, 2026-12-16 ([#363](https://github.com/viko-nexus/organon/pull/363)).
     The git refs are the same as Node's, so each host reads and undoes the other's turns. Node still
     does this for its own chats.
     - Undo takes back only files that still hold exactly what the turn left. It is refused while a
       chat works in the worktree, when another chat ran at the same time, and after a commit.
     - What ran beside a turn is read from `chat.db`, where both hosts write their turns. Rust tells
       Node of its turns over the bridge, since Node marks its own from memory.
     - Compared on the same repositories, with 462 changed files: Node and Rust gave the same card,
       the same Undo and the same files, index and refs after it, also when one undid the other's turn.
     - Found by the independent review and fixed in both hosts: when a turn had replaced a file with a
       folder, or the other way round, Undo could remove the replacement and not put the original
       back. Both now stay as they are. Fixed in Rust: after a `git gc`, snapshots could fail in a
       worktree on every turn, and a turn's end waited for other chats' git work.
   - [x] #363 installed 2026-12-16 23:50 WITA (commit `b287951372`): signature, bundle hashes, local API
     and chat list checked.
   - [ ] The card and Undo in the installed app, with the snapshot setting turned on (off by default). Not verified as of 2026-12-31.
   - [x] The Rust host reviews its own chats for the owner's memory, 2026-12-17 ([#365](https://github.com/viko-nexus/organon/pull/365)), as
     [D-93](../product/decisions.md#d-93--2026-12-12--agent-settings-in-two-places-memory-review-moves-to-the-rust-host) asked. The rules are D-89's and D-101's: every tenth prompt, off by default, one at a time.
     - Both hosts write the same memory files, under the same lock and with the same safety gate.
     - The agent's CLI runs on the default account picked in Usage, the one whose quota is checked.
       host-service runs it on the system login.
     - Prompts are counted from the chat's journal, so the count goes on after an idle stop or a
       restart. Sub-agents' prompts no longer count. Node still counts in memory, from 0.
     - A review still running when the app quits is stopped with the other agents.
     - A chat on 9Router is reviewed by Claude's own CLI on that account, as host-service does.
     - Compared with host-service on the same input: the same prompt, the same verdicts, and
       byte-identical memory files. One real run with Claude Haiku gave a valid proposal in 4.3 s.
   - [x] #365 installed 2026-12-17 00:40 WITA (commit `dc7c9ac183`): signature, bundle hashes, local API,
     chat sessions and profile migration passed; the installed UI was not checked. Rollback bundle:
     `~/.organon/install-365/Organon-prev.app`.
   - [ ] A review in the installed app, and real ones with Codex, Antigravity and OpenCode. Not verified as of 2026-12-31.
   - [x] The Rust host decides what the sidebar and notifications show of its chats, 2026-12-17
     ([#366](https://github.com/viko-nexus/organon/pull/366)). `chat_report.rs` holds each terminal's chat, its state, queue and background
     work, and the notification with the agent's reply. host-service puts that on its list and its
     event bus, which stay there until phase 13, and reads the login's account. `createChatAgentBridge`
     now serves only the chats Node runs, so it can go with `chat-v3`. Two faults went with the move:
     the background work of Rust chats never reached the sidebar, and a sub-agent's reply could
     become the text of the "finished" notification.
   - [x] #366 installed 2026-12-17 01:19 WITA (commit `3c23946be1`): signature, bundle hashes, local API,
     chat sessions and profile migration passed; the installed UI was not checked. Rollback bundle:
     `~/.organon/install-366/Organon-prev.app`.
   - [ ] Seen in the installed app: the sidebar status, a notification and background work of a Rust chat. Not verified as of 2026-12-31.
   - [ ] (moved) Not built: the port hints read from streamed text (ports are still found by the regular scan),
     and an unseen mark in the sidebar on Rust chats a restart cut off (the launch dialog offers them).
     Moved 2026-12-31 to [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30): port hints are still read only from terminal output
     ([terminal_layer.rs L319](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/terminal_layer.rs#L319)).
   - [ ] (moved) Not carried over from Node: taking Claude's task-notification text out of replies, the
     "waiting for background work" state, and options that are on or off.
     Moved 2026-12-31 to [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30); not rechecked in the Rust code.
   - [x] The CLI's `sessions resume` opens a stopped chat in Rust, 2026-12-17 ([#367](https://github.com/viko-nexus/organon/pull/367)): a Rust
     chat, or one Node made with an agent on the switch. It keeps the agent configuration the chat
     ran under, and says so when that one is gone. Rust also refuses unknown workspaces and chats
     itself in `sessions.list`, `get`, `read` and `resume`, with host-service's messages. Covered by
     fixture tests.
   - [x] #367 installed 2026-12-17 07:55 WITA (commit `f455a69503`): signature and bundle hashes passed,
     but the app ran on host-service alone. The Mac was busy as the owner came back to it, and the
     front door did not answer within its 10 seconds. The limit is 30 seconds since
     [#369](https://github.com/viko-nexus/organon/pull/369).
   - [x] #368 and #369 installed 2026-12-17 08:33 WITA (commit `c44c89083d`), with #367 in them: the front
     door runs, and signature, bundle hashes, local API, chat sessions and profile migration passed;
     the installed UI was not checked. Rollback bundles: `~/.organon/install-369/Organon-prev.app`
     (#367) and `~/.organon/install-367/Organon-prev.app` (#366).
   - [ ] A real `organon sessions resume` in the installed app. Not verified as of 2026-12-31.
   - [x] `opencode` on the switch, 2026-12-17 08:40 WITA, with the owner's yes ([D-106](../product/decisions.md#d-106--2026-12-17--opencode-goes-on-the-rust-switch)).
   - [ ] An OpenCode chat in the installed app, once its CLI is installed (1.15.5 or later). Not
     verified: `opencode` is still not on this Mac's `PATH` (checked 2026-12-31).
   - [x] Pi and Gemini CLI no longer run as chats, 2026-12-17 ([#372](https://github.com/viko-nexus/organon/pull/372), [D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)). Their chat
     code is gone from both hosts and the UI, with the `pi-acp` package. Both still run in a terminal.
   - [x] #372 installed 2026-12-17 09:02 WITA (commit `2447670f90`): signature, bundle hashes, local API,
     chat sessions and profile migration passed, and the front door names Claude, 9Router and OpenCode
     as its agents; the installed UI was not checked. Rollback bundle:
     `~/.organon/install-372/Organon-prev.app` (#369); deleted after the install of #376.
   - [x] The chat API's types left `chat-runtime`, 2026-12-17 ([#368](https://github.com/viko-nexus/organon/pull/368)). They are in
     [`chatApi.ts`](https://github.com/viko-nexus/organon/blob/71292fac32118e63b10240569b4a3d4806525e2f/app/packages/chat/src/client/chatApi/chatApi.ts)
     of the chat package, and the UI reads only those. While Node still serves the API, its router
     does not compile when it differs from them.
   - [x] What still imports `chat-runtime` outside host-service, and goes with it: the tests of the chat
     package and one of the desktop (they run the real Node runtime as their host), the
     `agent-harness` package (`acp-stream`), and the database migrations the desktop bundles.
     Done 2026-12-30 in 7-r6 and 7-r7: the tests run on a fake ([#666](https://github.com/viko-nexus/organon/pull/666)), `acp-stream` moved into
     `agent-harness` ([#668](https://github.com/viko-nexus/organon/pull/668)), the migrations moved to the Rust host ([#667](https://github.com/viko-nexus/organon/pull/667)), and `chat-runtime`
     was deleted ([#673](https://github.com/viko-nexus/organon/pull/673)).
   - **Retirement plan, 2026-12-30** ([D-128](../product/decisions.md#d-128--2026-12-30--chat-v3-retires-chats-never-go-to-node)), from a code survey at
     [`55fd4b95ea`](https://github.com/viko-nexus/organon/commit/55fd4b95ea). All five agents are on the switch, so what is left is every place
     that still hands a chat to Node, and Node's own leftovers. One PR each, in this order:
     - [x] 7-r1 · `startsInRustChat` names `agy` (it was left out after D-116), 2026-12-30 ([#650](https://github.com/viko-nexus/organon/pull/650)).
     - [x] 7-r2 · 2026-12-30 ([#654](https://github.com/viko-nexus/organon/pull/654)) · Fork and import evict on (`ORGANON_NEXT_FORK_IMPORT_EVICT=1`, built in #552): an
       import at the cap with no resting chat is refused (D-119's fallback A) instead of going to Node.
       Found 2026-12-30: #552 left that import going to Node even with the flag
       ([import.rs L57-L59](https://github.com/viko-nexus/organon/blob/dac38a6b38/app-rs/crates/host/src/native_chat/import.rs#L57-L59));
       the 7-r2 PR refuses it and pins both cases in `import_at_the_cap_with_no_resting_chat_is_refused`.
     - [x] 7-r3 · 2026-12-30 ([#655](https://github.com/viko-nexus/organon/pull/655), off) · Rust never hands a chat to Node, behind `ORGANON_NEXT_NO_NODE_FALLBACK=1`: a failed
       launch, a resume that is not a Rust agent session, a failed import or takeover return an
       error the pane shows with Start new; `discover` answers unsupported; a move to a provider
       not served here is refused; `leaves_to_node` is false.
       Built 2026-12-30, off: the flag is read by the Rust host only, the desktop does not set it
       until 7-r5. Under it a failed start answers `CONFLICT` with the agent's error (`NotStarted`),
       a resume nothing here can open answers "This conversation cannot be opened here", and
       `discover` answers `supported: false`. Still to Node with the flag: a create of a harness
       this host does not serve at all (no Rust agent for it), which only host-only mode refuses.
       Review notes for 7-r5 and 7-r7: the flag must not go on before 7-r4, since `node_lets_go`
       answers no without a bridge and every Node chat would then be refused; under the flag
       `discover` hides a real agent error as `supported: false`; the per-agent `gateways` gate is
       bypassed (moot while 9Router takes gateways); with fork/import evict on, an import can stop
       a resting chat and still go to Node when its agent fails to open.
       Dev-app E2E on main [`a6709ddfe2`](https://github.com/viko-nexus/organon/commit/a6709ddfe2): an import at the cap with 8 busy chats was refused
       (409, no receipt, no Node row); with the flag off a failing agent still went to Node and the
       host log named why (#646).
     - [x] 7-r4 · Node's leftover chats without Node, behind `ORGANON_NEXT_NODE_CHATLESS=1`: Rust takes
       over an open Node chat when its pane opens it (D-105, no answer from Node counts as yes),
       closes and streams Node rows from chat.db, answers turn changes and Undo for them, and lets
       retention and archive include them. chat.db is backed up before this is switched on.
       Built 2026-12-30, off ([#660](https://github.com/viko-nexus/organon/pull/660)): the flag is read by the Rust host only and counts only
       together with `ORGANON_NEXT_NO_NODE_FALLBACK` (alone, a create this host does not serve
       would still start in Node, unseen here); host-only mode implies it. The desktop does not set
       it until 7-r7. Under it `node_lets_go` answers yes
       without asking Node, Node's live list counts as empty (reads, Undo's busy check), a takeover
       whose agent lost the conversation goes on here with the notice instead of going to Node, a
       `closeSession` or `undoTurnFiles` of a Node chat runs here (no epoch or running-turn
       check: a turn the row still shows as running is settled first, and a chat already gone
       closes as nothing, as in Node), its stream replays from chat.db, and `getTurnChanges` reads the same
       git refs Node wrote. Retention purges a Node chat only once it is closed; an open one
       waits for its pane (D-128 asked only about closed ones). Archive needs no change: both
       hosts' workspace close stops only live agents, and a Node chat has none under the flag.
       Still to Node with the flag: `getQueue` of a Node chat (its answer for a chat not running is
       empty either way), the CLI's `sessions.*` calls on a Node chat, and what 7-r3 leaves.
       Dev-app E2E on main [`238ae694bc`](https://github.com/viko-nexus/organon/commit/238ae694bc), both flags on in the dev host only: a Node chat opened
       from its pane was taken over into a `rust:` chat with its history and the old row closed
       idle; a close of another Node row and of a gone session answered OK; with
       `NODE_CHATLESS` alone a Node chat stayed Node's. Flag off: Node chats opened, streamed and
       closed as before. Not verified: turn changes and Undo of a Node turn (Node wrote no turn
       refs with its snapshot setting off), and Rust's purge of closed Node rows.
       Found for 7-r7: while host-service runs, its own retention (`retention.ts`) deletes every
       inactive Node chat past the cutoff, open ones too, whatever the flag says; Rust's rule
       (closed only) takes over only when Node is gone.
     - [x] 7-r5 · Switch 7-r3 on, with a dev-app E2E (a missing agent binary shows its error once,
       the cap with every chat shown is refused, an import at the cap is refused); install; a few
       days with no "create goes to Node" line in the host log.
       Switched on 2026-12-30 ([#663](https://github.com/viko-nexus/organon/pull/663)): the desktop sets `ORGANON_NEXT_NO_NODE_FALLBACK=1` for host-service and
       the Rust host. Dev-app E2E on [`bf10d3f857`](https://github.com/viko-nexus/organon/commit/bf10d3f857), 5 of 5 PASS: the flag in both processes and
       `NODE_CHATLESS` absent; a failing agy launch showed its error once with Start new and no
       retry; a missing OpenCode binary answered 409 with no receipt and no Node row; with 8 busy
       chats a new chat and an import were refused; an open Node chat was taken over from its pane
       into a `rust:` chat with its history; a Claude chat started, answered and closed here. The
       host log of the installed app had no "create goes to Node" line before the switch. Open:
       the few days of host log after the install. Seen, not fixed: a failed New Workspace create
       launches the agent twice in the same second (the workspace launch and the pane's own
       `createSession`), and a missing OpenCode binary reads as "below the version chat needs".
       Closed 2026-12-31, superseded: 7-r8a ([#678](https://github.com/viko-nexus/organon/pull/678)) deleted the Node create hand-off, so the
       host log can no longer say "create goes to Node". The two findings are in [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30).
     - [x] 7-r6 · Moves, no behaviour change: the chat DB migrations to `app-rs/crates/host/`,
       `acp-stream` into `agent-harness`, the shared types out of `chat-v3/`, the tests that ran the
       Node runtime onto a small protocol fake. Done 2026-12-30, one review round each:
       - [#667](https://github.com/viko-nexus/organon/pull/667): `app-rs/crates/host/chat-migrations/`, 15 files moved byte for byte (sha256 equal);
         the app still ships them at `resources/chat-migrations` and both hosts read
         `ORGANON_CHAT_V3_MIGRATIONS` as before. The installer now checks the bundle has them, since
         the desktop's resource copy skips a missing source without an error.
       - [#668](https://github.com/viko-nexus/organon/pull/668): `@organon/agent-harness/acp-stream` (with `sessionStream`, `itemMapping`, `wire` and
         the two filters); `agent-harness` no longer depends on `chat-runtime`.
       - [#665](https://github.com/viko-nexus/organon/pull/665): `host-service/src/chat-agents/` holds the catalogue, agent env and CLI, installed
         agents, cwd resolver and the Rust host chat client; `isRustSession` and
         `attachedFilesBlock` are in `@organon/chat/core`.
       - [#666](https://github.com/viko-nexus/organon/pull/666): the chat package tests and the desktop's `closeChatForAccountSwitch` test run on
         `@organon/chat/testing`'s `fakeChatHost`. Its limits: published frames are journaled,
         deltas are not coalesced, queued prompts never drain, a close writes no event.
       Left for 7-r7, since they drive the Node runtime: `chat-v3/promptChatSession.ts` (used by
       `terminal-agents/send-to-agent.ts`), `chat-sync/chatSync.ts`, the `ChatRuntime` types in
       host-service, and the host-service tests that run the real runtime (`memory/review.test.ts`,
       `chat-sync/chatSync.test.ts`, `sessions.test.ts`, `test/integration/chat-read-parity.ts`,
       `scripts/acp-smoke.ts`). A turbo-cached host-service build does not see a new migration now
       that they sit outside the package; the release build does not use turbo.
     - [x] 7-r7 · Delete `chat-v3` and `chat-runtime`; the desktop turns 7-r4 on in the same bundle;
       E2E of an old Claude and the old Antigravity chat reopened from a pane, the history picker,
       CLI `sessions create`/`resume`/`send`, an automation, archive and Undo. Rollback is the
       previous bundle (D-124).
       Done 2026-12-30 from a code survey, as one package (D-129), one review round:
       - [#672](https://github.com/viko-nexus/organon/pull/672): under `node_chatless()` the Rust front door sends nothing on `/chat-v3` to Node.
         Reads of a Node row come from chat.db (`getSession` backfills the agent session from the
         journal), `closeSession` and `undoTurnFiles` run here, other calls on a Node row that was
         not taken over answer 409 "This chat stopped. Open it again to go on.", a create of an
         agent not run here answers `no_chat_here`, `panes.newTab` takes any chat.db ID, and the CLI
         `sessions resume` of a Node row opens it here (QA2 F-2).
       - [#671](https://github.com/viko-nexus/organon/pull/671): host-service callers (send-to-agent, `agents.run`, the sessions router,
         automations' `capabilities`, panes, the bridge's checkpoint message) run without the Node
         runtime; a chat target with no Rust host is an error, never a terminal.
       - [#673](https://github.com/viko-nexus/organon/pull/673): `app/packages/chat-runtime`, host-service `chat-v3/` and `chat-sync/` are deleted
         (39,063 lines), and the desktop sets `ORGANON_NEXT_NODE_CHATLESS=1`. The chat migrations
         still ship; the Rust host migrates chat.db alone.
       Dev-app E2E on the combined change (QA1, 11 of 12 PASS and a restart PASS; evidence in
       `~/.organon/evidence/phase20-7r7-20261230/`): both flags set and no chat code in host-service;
       an old Claude and an old Antigravity Node chat taken over from their panes with history; a
       closed Node chat opened from the history picker; CLI `sessions` create, list, read, send,
       close, resume and import; an automation as a chat and one that continues it, no terminal;
       New Workspace with a first agent; `agents.run` continuing a chat; archive; fork from a pane;
       the Usage page; no `/chat-v3` call and no "create goes to Node" line in the host logs.
       Partly: Undo and turn changes of a Rust turn passed through the API, but the pane showed no
       changes card; a Node turn's Undo was not tested (the seed had no turn refs). The F-2 fix was
       covered by a Rust test, not by this E2E.
       Known since 7-r7: the `next-terminals-off` and `next-front-door-off` files, and the
       standalone host of `organon start`, now leave the app with no chats; the installer refuses
       while either file exists, and the undo is the previous bundle (D-124, D-128).
       Installed 2026-12-30 19:09 as install-674 (merge [`168d847c2a`](https://github.com/viko-nexus/organon/commit/168d847c2a)): signature, bundle hashes,
       local API, chat sessions and profile migration passed; both host processes run with
       `NO_NODE_FALLBACK=1` and `NODE_CHATLESS=1`; `/next/stats` showed 120 calls in Rust and 1 in
       Node; no "create goes to Node" line and no missing-module error in the host logs. chat.db
       (6.5 GB, 1,290 sessions) was backed up after the app quit and passed `integrity_check`
       (`~/.organon/install-674/chat.db.backup`). Rollback: `~/.organon/install-674/Organon-prev.app`
       with that backup. The installed UI was not checked.
       Follow-ups for the next phase (D-129): archive leaves an open Node row in chat.db open; a CLI
       resume of a Node row leaves its old row open; the pane's changes card did not show for a
       snapshot turn with the fake agent; `getTurnChanges` without `workspaceId` answers 404; Node
       code that only chat-v3 used (`memory/review.ts` helpers, `claudeInstructionsMeta`,
       `createResolveCwd`, `chatSelectionScope`, `resolveAgentCli`, `cliFloor`, `ClosedMidTurnChat`,
       `SHARED_TURN_TRAILER`, the workers' checkpoints task).
       Carried into phase 13: R2 ([#685](https://github.com/viko-nexus/organon/pull/685)) fixed the two open rows and the 404; the changes card
       is in [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30); the Node helpers stay as host-service source that no build ships since R6
       ([#688](https://github.com/viko-nexus/organon/pull/688)).
     - [x] 7-r8 · Rust cleanup: the Node hand-off code goes (old `node` receipts are still read), the
       flags become the default, and `rust-chat-on` is no longer read or written.
       Step list fixed 2026-12-30 from a code survey on [`265d297e06`](https://github.com/viko-nexus/organon/commit/265d297e06) (D-129), one install:
       - [x] 7-r8a · [#678](https://github.com/viko-nexus/organon/pull/678) · Rust native chat and front door: delete the Node create hand-off
         (`forward_node_creates`, `reserve_node_creates`, `keep_node_create`, `send_create_to_node`),
         `leaves_to_node`, `node_lets_go` and the chat-release call, `chat_live`, `node_chat_answers`
         and the `/chat-v3` proxy, moves to Node targets and the `checkpoint` bridge message; a
         pane's takeover of a Node row stays. All five agents are always served; `rust-chat-on`
         and the resume-only list go. An old `node` create receipt is still read and answers
         `no_chat_here`.
       - [x] 7-r8b · [#679](https://github.com/viko-nexus/organon/pull/679) · The chat flags leave the Rust host's `Ctx` (`NO_NODE_FALLBACK`, `NODE_CHATLESS`,
         `CHAT_EVICT`, `FORK_IMPORT_EVICT`, `PARALLEL_START`, `CHAT_DIRECT`, `LIVE_LAUNCH_OPTIONS`,
         `PANES_CHAT`): their behaviour is the only one.
       - [x] 7-r8c · [#677](https://github.com/viko-nexus/organon/pull/677) · The desktop stops setting those flags; host-service drops the `checkpoint`
         message (after 7-r8a, since its schema would refuse a batch that still has one); docs and
         the installer stop reading `rust-chat-on` (the file stays on disk for a rollback).
       - Kept as they are, until phase 13: `CHAT_BINDINGS` and `SESSION_ACCOUNT` (host-service reads
         them with the terminals), `next-front-door-off` and the installer's refusal of it, and the
         standalone `organon start` host with no chats. Closed 2026-12-31: the flags and the off file
         are gone since R4 and R5 ([#687](https://github.com/viko-nexus/organon/pull/687), [#686](https://github.com/viko-nexus/organon/pull/686)), and `organon start` runs the Rust host
         since R6 ([#688](https://github.com/viko-nexus/organon/pull/688)).
       - Done 2026-12-30, one review round (QA2: no blocking finding; every deleted branch was a
         flags-off or Node path). 7-r8c keeps the bridge's `checkpoint` message as a no-op, since
         its schema refuses a whole batch with an unknown kind; it goes with the bridge in phase 13.
         Dev-app E2E on the three together (QA1, 12 of 13 PASS, evidence in
         `~/.organon/evidence/phase20-7r8-20261230/`): with no `rust-chat-on` file, Claude, 9Router
         (Claude on the fake gateway), OpenCode, Codex and Antigravity each created a chat, ran a
         turn and closed it; no `/chat-v3`, `chat-live` or `chat-release` call reached
         host-service; a Claude and an Antigravity Node row were taken over from their panes with
         history; Undo and turn changes of a Rust turn; a retried `node` receipt made no second
         chat; at the cap a create, a fork and an import each stopped a resting chat and an import
         with none was refused; two creates at once; New Workspace with a live model, effort and
         Fast; `panes.newTab` and `close`; CLI `sessions` create, send, close, resume; a failed
         launch shown once with Start new; old Pi and Gemini rows readable and refused to reopen; a
         restart, with none of the 8 flags in either host's env. Partly: with `next-terminals-off`
         a chat still started through the API, but the window stayed blank for about 2.5 minutes
         and the CLI was not checked (the run stopped at the disk limit).
         Installed 2026-12-30 22:54 as install-680 (merge [`277a6d3e64`](https://github.com/viko-nexus/organon/commit/277a6d3e64)): signature, bundle hashes,
         local API, chat sessions and profile migration passed; the host log names Claude,
         OpenCode, Codex and Antigravity as served with no `rust-chat-on` read; none of the 8 chat
         flags is in either host's env; `/next/stats` showed 178 calls in Rust and 1 in Node; no
         `/chat-v3`, `chat-live` or "goes to Node" line in the logs. The installer's idle check
         now waits when chat.db is busy instead of stopping (the first try stopped with
         `OperationalError`). The installed UI was not checked. Rollback:
         `~/.organon/install-680/Organon-prev.app` (install-674).
         Follow-ups for the next phase (D-129): no test covers a move whose chat is closed while
         the next one opens, nor a move to a Codex target; a retried `node` receipt answers "This
         agent's chats cannot start in this host", which reads wrong for an old create; any
         non-`rust:` session ID, malformed ones too, answers "This chat stopped"; the CLI cannot
         read Pi and Gemini rows; the pane's changes card still does not show for a snapshot turn
         with the fake agent; the blank window with `next-terminals-off`.
         Carried into phase 13: R2 ([#685](https://github.com/viko-nexus/organon/pull/685)) took the two tests, the receipt wording and the
         non-`rust:` IDs; R5 ([#686](https://github.com/viko-nexus/organon/pull/686)) removed `next-terminals-off`; the Pi and Gemini rows and the
         changes card are in [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30).
     - Live data on 2026-12-30 (read-only): 28 open chats Node made (27 Claude, 1 Antigravity), 968
       closed ones, 2 create receipts with owner `node`.

Each step: one PR, its tests, one review round, a check in the installed app, and the resource
journal compared before and after (D-61's performance rule).

## What still needs `chat-v3`

Read from the code on 2026-12-16. `chat-v3` and `chat-runtime` go once every line is closed.
Closed 2026-12-30: both were deleted in step 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673)). The table is the record.

| What Node still does | What it waits for |
|---|---|
| Runs new Antigravity chats | Nothing: live check passed and on the switch since 2026-12-30 ([D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)) |
| Runs new Codex chats | Nothing: live check passed and on the switch since 2026-12-24 ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)) |
| Runs Claude chats on 9Router and other gateways | Nothing: on the switch since 2026-12-16 ([#353](https://github.com/viko-nexus/organon/pull/353)), live turn seen that day |
| Runs OpenCode chats | Nothing: on the switch since 2026-12-17 ([D-106](../product/decisions.md#d-106--2026-12-17--opencode-goes-on-the-rust-switch)); in use since 09:02 WITA. The CLI is not installed on this Mac |
| Runs Pi and Gemini CLI chats | Nothing: dropped on 2026-12-17 ([#372](https://github.com/viko-nexus/organon/pull/372)) |
| Lists the conversations an agent had outside Organon, for agents that are not on the switch | Their names on the switch; Rust lists its own since [#359](https://github.com/viko-nexus/organon/pull/359) |
| Resumes a chat by ID (`sessions.resume`), for its own agents | Their agents' names on the switch; Rust resumes the others since [#367](https://github.com/viko-nexus/organon/pull/367) |
| Looks a chat up for `panes.newTab` | Moves with the pane bridge in phase 13 ([D-108](../product/decisions.md#d-108--2026-12-17--panesnewtab-moves-to-rust-in-phase-13)). Until then it stays in host-service, and [its lookup](https://github.com/viko-nexus/organon/blob/2447670f90/app/packages/host-service/src/trpc/router/sessions/session-service.ts#L99-L123) must ask the Rust host instead of `chat-runtime` in the PR that removes `chat-v3` |
| Opens chats it made before the switch | Rust takes over Claude's ([#356](https://github.com/viko-nexus/organon/pull/356)); the others follow with their agent's name on the switch |
| Sidebar status and notifications, for its own chats | Their agents' names on the switch; Rust decides its own since [#366](https://github.com/viko-nexus/organon/pull/366). The list and the event bus stay in host-service until it retires (phase 13) |
| Reviews its own chats for the owner's memory, and tells Rust which logins are at their limit | Their agents' names on the switch; Rust reviews its own since [#365](https://github.com/viko-nexus/organon/pull/365). The usage reading stays in host-service until it retires |
| Turn snapshots and Undo, for its own chats | Their agents' names on the switch; Rust does its own since [#363](https://github.com/viko-nexus/organon/pull/363) |
| Gives the CLI the types of `sessions.*` | They come from host-service's own router, so they move with it (phase 13). The UI's moved on 2026-12-17 ([#368](https://github.com/viko-nexus/organon/pull/368)) |

Also open, not tied to Node:

- At most eight Rust chats run at once. The next new one goes to Node, and a stopped one does not
  reopen until another rests or closes. Closed 2026-12-30: at the cap the chat that rested longest
  stops ([D-119](../product/decisions.md#d-119--2026-12-25--at-the-chat-cap-the-chat-that-rested-longest-stops-its-agent)), with no flag since 7-r8b ([#679](https://github.com/viko-nexus/organon/pull/679)); an import with no resting chat is
  refused ([#654](https://github.com/viko-nexus/organon/pull/654)). Fork and import eviction is in [phase 13's next-phase follow-ups](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30).
- New Rust chats start one after another, and the caller waits for the agent. An automation gives up
  after 90 seconds, so many at the same minute could report a failure although the chat runs.
  Closed 2026-12-30: parallel starts are the only behaviour since 7-r8b ([#679](https://github.com/viko-nexus/organon/pull/679)).

## Step 3 execution order

1. Start with Antigravity (`agy acp`), the native agent that completed a prompt in step 1. Add
   Rust-owned session creation and agent lifecycle behind the front door without changing the UI
   contract. Give each session one owner and route its prompt, stream, cancel, and close to that owner.
2. Exercise first and second turns, reconnect, cancel, close, launcher failure, and Node fallback
   with a temporary database. Then run a real Antigravity smoke test and compare host resources.
3. Add OpenCode and Gemini behind the same ownership path after checking their actual ACP behavior.
   Do not count Gemini's rejected `session/new` as a passing live test. Claude, Codex, and Pi remain
   in Node until step 4.

### Antigravity verification without blocking on quota

- **CI:** [Native chat fixtures](../../.github/workflows/native-chat-fixtures.yml) use a local ACP
  fixture and temporary databases, with no provider login or key. The suite covers create, replay,
  reconnect, approvals, cancel, close, and pre-ownership Node fallback. Run the same tests locally:

  ```sh
  cd app-rs
  cargo test --locked -p organon-next-host --test front_door
  ```

- **Live smoke:** run explicitly with the real `agy` binary in `TEST_AGY_BIN`. To test the
  [Gemini API key mode](https://antigravity.google/docs/ide/extensions/acp/), load
  `TEST_AGY_GEMINI_API_KEY` from a local secret store before running the command. The test passes
  it in the ACP child's environment and selects `gemini-api-key`; it does not put the key in chat
  input, RPC frames, launch arguments, or the fixture DB. Do not put the key in a shell command,
  workflow secret, or tracked file. Use a test key with known quota and billing controls.
  The 2026-12-13 API-key smoke reached the Gemini Developer API, but its default
  `gemini-3.1-pro` returned HTTP 429 with a Free Tier limit of zero. The harness now selects
  and confirms the first advertised, exact free-tier ID in this order: `gemini-3.6-flash`,
  `gemini-3.8-flash`, `gemini-3.1-flash-lite`, `gemini-2.5-flash-lite`, or `gemini-2.5-flash`.
  3.6 moved ahead of 3.8 on 2026-12-15, after the live cancel run's first prompt got HTTP 503
  "This model is currently experiencing high demand" from Gemini 3.8 Flash and never finished.
  The installed ACP advertised 3.8 and 3.6, but not the earlier Flash-Lite IDs; before this update
  the same fixture catalog reproduced HTTP 418 at creation. The two added IDs have a published
  [Gemini API Free Tier](https://ai.google.dev/gemini-api/docs/pricing). The harness sends no prompt
  if no listed model is offered or if the change is not confirmed. A free-tier listing does not guarantee quota in
  the key's project; check [AI Studio rate limits](https://aistudio.google.com/rate-limit).
  Local fixtures verify the selection. On 2026-12-13 the owner's terminal run passed the live
  two-turn smoke with a reconnect between prompts, in 31.88 seconds. The local ACP log
  (`acp-server-20261213_114421-17927.log`, lines 57–78) confirms API-key authentication,
  selection of Gemini 3.8 Flash, and both prompts. The 2026-12-15 run added live cancellation
  (see step 3c above). This is API-key evidence only, not Node fallback, subscription acceptance,
  or production cutover evidence.

  ```sh
  cd app-rs
  TEST_AGY_BIN=/absolute/path/to/agy cargo test --locked -p organon-next-host --test front_door \
    real_antigravity_two_turns_through_native_routes -- --ignored --exact
  ```

- **Subscription-only follow-up, deferred:** without `TEST_AGY_GEMINI_API_KEY`, the live test uses
  the usual login. The 2026-12-12 trial and 2026-12-13 retry hit quota. The 2026-12-13 quota read
  reported zero weekly Gemini quota and a reset of `2026-12-19T04:32:58Z`. Run after `agy usage --json`
  shows headroom. This check does not block work on other providers or on the Rust runtime. Keep
  the subscription path on Node until verified; the API-key pass does not verify it.
  Done 2026-12-30: the subscription check passed (step 3,
  [D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)).

## Risks

- Chat is the core of Organon: a wrong port shows at once. Mitigated by the per-session owner,
  the fallback to host-service and record/replay. (The fallback and record/replay are gone since
  phase 13's R4 and R6.)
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
