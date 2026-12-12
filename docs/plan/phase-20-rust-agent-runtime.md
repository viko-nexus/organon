# Phase 20 · The agent runtime moves to the Rust host

**Status: approved 2026-12-12 ([D-95](../product/decisions.md#d-95--2026-12-12--the-agent-runtime-moves-to-the-rust-host)). Not started.**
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

The phase 13 way, behind the front door: the Rust host answers a chat call when it can and hands
the rest to host-service (`Answer::Original`), and `record`/`replay` check both answer the same.
A session is owned by one host from start to end, so a session never moves between hosts
mid-turn.

1. [ ] **Spike.** A Rust ACP client drives `agy acp` and `gemini --acp` for one prompt and one turn,
   then the Claude translator; measure memory against today's runtime. Decide whether the
   `agent-client-protocol` crate is used or the messages are written by hand.
2. [ ] **Read side.** `chat.db` reads: session lists, history, the stream replay of a closed
   session.
3. [ ] **New sessions in Rust** for the native-ACP agents (Gemini, OpenCode, Antigravity): launch,
   prompt, stream, cancel, close, with host-service still serving the others.
4. [ ] **Claude, Codex and Pi** through their translators.
5. [ ] **Usage limits, turn failures and handoffs** in Rust; phase 19's fallback steps 2 to 6 are
   built here.
6. [ ] **Memory and instruction injection, attachments, retention, resume after an update.**
6a. [ ] **Agents take effect in chats (phase 19 step 8 rest, D-98):** an agent's Instructions
   and Rules (permissions) go into its chats; the phase 4 roles become agents (name, title,
   instructions from `agents/<role>.md`, rules from `roles/<role>.settings.json`); the Deployer's
   stop-for-a-yes applies in chat too; then the role rows under the Claude provider are removed.
7. [ ] **host-service's `chat-v3` retires**; phase 13's milestone B then needs no TypeScript agent
   runtime.

Each step: one PR, its tests, one review round, a check in the installed app, and the resource
journal compared before and after (D-61's performance rule).

## Risks

- Chat is the core of Organon: a wrong port shows at once. Mitigated by the per-session owner,
  the fallback to host-service and record/replay.
- The translators' behaviour is only known from their output; a Rust client must handle every
  ACP message they send (steering, async tasks, permission prompts).
- Size: about 17,000 lines of TypeScript, several phase 13 waves of work (estimate, not counted
  in detail).
