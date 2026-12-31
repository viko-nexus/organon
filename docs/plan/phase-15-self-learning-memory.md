# Phase 15 · Self-learning memory, after Hermes Agent

**Status: approved 2026-12-03 (D-86); stage 1 changed to an automatic review on 2026-12-06 (D-89).** The owner asked to study how
[Hermes Agent](https://github.com/nousresearch/hermes-agent) updates its own memory when something
should be improved, so Organon's agents get smarter over time, and to record it as a plan first.
Stage 1 is merged in [#242](https://github.com/viko-nexus/organon/pull/242) and installed on
2026-12-09 (see [Stage 1 tasks](#stage-1-tasks)). Its Memory page was replaced by the
[in-chat revision](#approved-revision-memory-updates-in-chat) on 2026-12-13. Still open: fresh-chat
recall with real providers.

Source read: hermes-agent at
[`82d59654`](https://github.com/nousresearch/hermes-agent/tree/82d59654ddc805afa47f9a05fdb413fd0e07e186)
(cloned read-only to `~/.organon/scratch/research/hermes-agent`; nothing from it was run).

## Approved revision: memory updates in chat

**2026-12-13 ([D-101](../product/decisions.md#d-101--2026-12-13--memory-updates-in-chat-with-an-opt-in)).** Remove the standalone Memory page and approval cards. Keep one opt-in in Settings › General.

| Reference | Observed behavior |
|---|---|
| OpenBot | Has [Memory and Learning settings](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/renderer/src/features/servers/ServerMemorySection.tsx#L18-L81) for host capabilities, limits, review, skill learning, and browsing memory. Separately, it formats changes as a [system conversation message](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/memory-changes-message.ts#L12-L35). The settings component is not evidence that OpenBot uses Organon's approval queue. |
| Paradev | No dedicated persistent agent-memory Settings route or self-learning equivalent was found in the checked [desktop Settings tree](https://github.com/paradevai/paradev/tree/e94456455950ab55e3c3ee709c76a91f83aa2d14/apps/desktop/src/renderer/routes/_authenticated/settings) and [chat runtime](https://github.com/paradevai/paradev/tree/e94456455950ab55e3c3ee709c76a91f83aa2d14/packages/chat-runtime). Its similarly named [memory plan](https://github.com/paradevai/paradev/blob/e94456455950ab55e3c3ee709c76a91f83aa2d14/plans/20261117-host-service-memory.md#L1-L15) concerns process RSS and heap, not learned facts. This is a source snapshot, not a claim about all releases. |
| Hermes | Desktop has a [Memory section](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/apps/desktop/src/app/settings/constants.ts#L774) and [Memory Layers](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/apps/desktop/src/app/settings/memory/memory-layers.tsx#L160-L186) for configuration. Its [memory guide](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/website/docs/user-guide/features/memory.md#L329-L367) documents inline approval and staged `/memory pending`, `/memory approve`, and `/memory reject` commands. It does not require users to visit Settings for those approvals. |

**Behavior:** When automatic updates are off (default), skip the background review and keep using
saved memory in new chats. When on, run the existing bounded, quota-aware review and apply only
safe new proposals. Keep all safety filters, reject suspect or duplicate proposals, require an
exact current entry for replacement or removal, and never drain the legacy pending queue. Keep
saved and pending data intact on upgrade. Show a count-only system notice in the originating chat
only when something is committed; no approval cards or notification containing memory text.

- [x] Implemented 2026-12-13: Rust-owned opt-in, General settings, legacy route redirect, and
  a durable, localized chat notice. Existing memory injection is unchanged.
- [x] Verified 2026-12-13: 37 focused host tests, including a temporary real chat database,
  trigger and live subscriber, plus Rust preference persistence and legacy-queue preservation.
- [x] [#305](https://github.com/viko-nexus/organon/pull/305) shipped in the signed
  [#306 bundle](https://github.com/viko-nexus/organon/pull/306) on 2026-12-13 at 03:13 WITA.
  Signature, bundle hashes, local desktop API, and Rust chat list verified. This does not verify
  the Memory workflow or provider recall.
- [x] Installed UI readback, 2026-12-13 ([#306](https://github.com/viko-nexus/organon/pull/306)):
  Settings › General shows **Automatically update memory** off, with no host error. No standalone
  Memory link is present in Settings. A disposable native window was closed without toggling the
  shared preference or reading live memory entries.
- [x] Packaged-runtime acceptance, 2026-12-13 ([#306](https://github.com/viko-nexus/organon/pull/306)):
  started the installed host executable with a disposable home, database, and synthetic provider.
  Ten turns with updates off produced no writes or notices. Ten more after opt-in saved one exact
  entry and emitted one durable count-only notice. The legacy pending file was unchanged. A fresh
  fixture chat recalled the test label. The isolated host stopped and the temporary store was removed.
- [ ] Verify fresh-chat recall with real Claude, Codex, and Antigravity in a disposable setup.
  First installed-bundle probe, 2026-12-13: with a fresh home and only a synthetic memory entry,
  Claude and Antigravity turns failed with authentication-related errors. Codex reported a completed
  turn but did not return the test label. These results do not establish a provider quota limit or
  prove a memory-injection defect. The isolated host stopped and the disposable store was removed.
  A signed-in disposable setup is needed for the remaining live check. Do not copy production
  credentials, prompts, or memory into it.

Runtime injection moved to the Rust host in [phase 20](phase-20-rust-agent-runtime.md#how)
([native_chat.rs L2031](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat.rs#L2031)). Review
worker migration and skill learning were done in [phase 19 step 11](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order).

## What Hermes does

| Part | How | Evidence |
|---|---|---|
| License | MIT, "Copyright (c) 2025 Nous Research". Porting code is allowed if the notice goes with it (add it next to ours in `app/LICENSE.md`, hard rule 3). | [LICENSE](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/LICENSE#L1-L21) |
| Storage | Two plain files, `MEMORY.md` (agent notes) and `USER.md` (user profile), entries split by a `§` line, capped at 2,200 and 1,375 characters. Every write locks, rereads, changes and writes back. | [memory_tool_store.py L26](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool_store.py#L26), [L353-L401](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool_store.py#L353-L401), [config_defaults.py L1260-L1274](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/hermes_cli/config_defaults.py#L1260-L1274) |
| Tool | One `memory` tool: target `memory` or `user`, a batch of `add`/`patch`/`remove`; the cap is checked on the end result. A success reply says "do not repeat it"; three failed retries in a turn stop the attempts. | [memory_tool.py L373-L438](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool.py#L373-L438), [memory_tool_store.py L186-L221](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool_store.py#L186-L221) |
| Rules for the model | Save only facts that apply to every session; write facts, not instructions ("User prefers concise responses", not "Always respond concisely"); task know-how goes into skills. | [prompt_builder.py L195-L233](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/prompt_builder.py#L195-L233) |
| Trigger | After the reply, a forked copy of the agent reviews the chat: every 10 user turns for memory, every 10 tool steps for skills; a counter resets when the agent saved on its own. It sees a digest of older turns plus the last 24 messages, has at most 16 steps and only the memory, skill and read tools. About 30K tokens per review. | [turn_context.py L818-L827](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/turn_context.py#L818-L827), [turn_finalizer.py L634-L648](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/turn_finalizer.py#L634-L648), [background_review.py L408-L438](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/background_review.py#L408-L438) |
| Review prompts | "Save only facts GROUNDED in this conversation"; never turn a one-off request into a standing preference; user corrections ("stop doing X") are first-class skill signals; patch the skill in use before creating a new one; do not capture setup errors, one-off stories or unsolved failures. | [background_review.py L446-L655](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/background_review.py#L446-L655) |
| Safety | Exact duplicates refused; every write scanned for prompt injection, secrets and invisible Unicode, and a flagged entry shows as `[BLOCKED]` in the prompt; the unattended review may only add, its patch/remove wait for the user's approval; text telling the agent to edit `AGENTS.md`/`CLAUDE.md` is blocked. | [threat_patterns.py L68-L160](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/approval/threat_patterns.py#L68-L160), [memory_tool.py L179-L219](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool.py#L179-L219) |
| Reuse | Memory is frozen into the system prompt at session start (keeps the prompt cache); skills are listed by name and loaded on demand; a curator archives unused skills after 30 days. | [memory_tool_store.py L655-L681](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/tools/memory_tool_store.py#L655-L681), [curator.py L210-L264](https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186/agent/curator.py#L210-L264) |

## What fits Organon

Organon does not own its agents' loop (Claude Code, Codex and Antigravity run as their own CLIs),
and Claude Code already has memory files and skills in the same shape as Hermes'. So Organon takes
the **trigger, the review prompts and the safety gate**, not Hermes' storage or its fork code.

| Stage | What | Where |
|---|---|---|
| 1 | An automatic review, as in Hermes (D-89): after every 10 user turns the host builds a shortened transcript (digest + last 24 messages), sends one review request with the adapted Hermes prompt on a cheaper model with quota, and gets proposals as JSON. Every proposal goes through the safety gate (duplicates, size cap, injection, secrets and invisible-Unicode scan). Additions are saved at once and shown to the owner, who can remove them; changes and removals wait for approval. Memory goes to the agent when a chat starts. Logged in `~/.organon/events.jsonl`. | host-service `chat-v3` turn-completed events ([journal.ts L102](https://github.com/viko-nexus/organon/blob/87bc62c25e6979081fc0508c6c4f10b4ea20a95d/app/packages/chat-runtime/src/journal/journal/journal.ts#L102)), a port of `MemoryStore` and `threat_patterns` to TypeScript, a notice in the app |
| 2 | Tuning from real use: interval, token budget, notice wording. | same |
| 3 | Skill review: corrections and fixed workflows become patches to skills in `~/.claude/skills`, with a change log, rollback and approval. | Rust host ([learning.rs](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/memory/learning.rs)), skills folder; built in [phase 19 step 11](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order) |

## Risks

- **Token cost:** about 30K tokens per review (Hermes' own figure); Organon cannot reuse an outside
  CLI's prompt cache, so reviews start cold. Interval, cheaper model and shortened history keep it
  down.
- **Bloat and overlap:** `CLAUDE.md`, Claude Code's own memory and Organon's file. Hard size caps and
  "one fact, one store".
- **Wrong memories:** keep "grounded only" and "facts, not commands"; unattended reviews add only,
  with approval.
- **Prompt injection:** web pages and tool output in a transcript can poison the reviewer. Scan on
  write and on load, require approval, never let a review write `CLAUDE.md` or `AGENTS.md`.
- **Parallel writers:** several worktrees can write at once; lock, reread, write.

## Owner decisions (2026-12-03, [D-86](../product/decisions.md))

1. **Automatic, as Hermes does** (changed 2026-12-06, [D-89](../product/decisions.md)). No button:
   the review runs every 10 user turns; safe additions are saved and shown to the owner, changes and
   removals wait for approval. The skill review comes later.
2. **Review model:** a cheaper model, chosen from the providers that still have quota (the same
   quota readings and fallback order the chat uses).
3. **Where memory lives:** two layers, chosen automatically by the reviewer as Hermes splits agent
   memory from the user profile:
   - **global** (`~/.organon/memory/global.md`) for facts that hold in every project, such as the
     owner's language and reply style;
   - **per project** (`~/.organon/memory/projects/<project-id>.md`) for facts about one project.
   Both are size-capped and kept outside the repositories. Organon gives them to the agent when a
   chat starts; how each provider takes them (system-prompt append, first message, or an import
   line) is checked in the stage 1 design.

## Stage 1 design (2026-12-06)

Owner approved the review model (the chat's own provider, small model) and the Settings Memory page
on 2026-12-09 ([D-90](../product/decisions.md)).

Code read at `42dc4861`; nothing was run. Below, `R` = `https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app`.

**How memory reaches each agent at chat start (no repository file is edited):**

| Agent | Method | Evidence |
|---|---|---|
| Claude, Claude on 9Router (`claude-acp`, every new Claude chat) | Join memory into the `append` string Organon already sends as `_meta.systemPrompt` | [acpHarnesses.ts L53-L56](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/chat-v3/acpHarnesses.ts#L53-L56), [claude-instructions.ts L21-L29](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/terminal-agents/claude-instructions.ts#L21-L29) |
| Codex (`codex-acp`) | `CODEX_CONFIG={"developer_instructions": …}` in the adapter's launch env; codex-acp 2.1.0 reads `CODEX_CONFIG` and sends it on `thread/start` | [acpHarnesses.ts L98-L107](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/chat-v3/acpHarnesses.ts#L98-L107) |
| Antigravity (`agy-acp`) | `sessionMeta` `{antigravity: {systemPrompt: {append}}}`; the `agy` binary holds error strings for exactly this key | [acpCatalogue.ts L85-L93](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/chat-v3/acpCatalogue.ts#L85-L93) |
| Any other harness | A hidden first-prompt part (`hidden: true` parts are kept out of the journal) | [liveSession.ts L121-L127](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/chat-runtime/src/sessions/liveSession/liveSession.ts#L121-L127) |

**Trigger:** count a chat's `user_message` items (not queued, not discarded, not from a parent) through
the runtime's `onAppend` hook ([journal.ts L141-L160](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/chat-runtime/src/journal/journal/journal.ts#L141-L160),
[app.ts L335](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/app.ts#L335)); every 10th starts one review.

**Review input:** the chat's items through `runtime.commands.getItems`
([commands.ts L1156-L1185](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/chat-runtime/src/commands/commands/commands.ts#L1156-L1185)), as
"User:/Agent:" text, a digest of older turns plus the last 24 messages, bounded with
`boundTranscriptText` ([session-handoff.ts L67](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/shared/src/session-handoff.ts#L67)).

**Review call:** reuse `runHeadlessAgent` + `resolveNonInteractiveCommand`, which already run a small
model per provider with tools off for prompt suggestions
([ai-workspace-names.ts L193-L239](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/trpc/router/workspace-creation/utils/ai-workspace-names.ts#L193-L239),
[suggestion.ts L28-L50](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/trpc/router/prompt-suggestions/suggestion.ts#L28-L50)).
Skip the review when the provider's quota reading says it is at its limit
([usage.ts L165-L182](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/trpc/router/usage/usage.ts#L165-L182)).

**Store:** `~/.organon/memory/global.md` and `projects/<project-id>.md` (a chat's `scopeId` is its
workspace; workspaces without a project get global memory only,
[agentEnv.ts L15-L29](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/chat-v3/agentEnv.ts#L15-L29)); `§`-separated
entries, size caps, lock-reread-write; port of Hermes' `MemoryStore` and `threat_patterns` with the
MIT notice in `app/LICENSE.md`.

**Telling the owner:** an OS notification through the desktop bridge
([show-desktop-notification.ts L9-L40](https://github.com/viko-nexus/organon/blob/42dc486117fb2e9ea0223c4d25b413a702799aeb/app/packages/host-service/src/trpc/router/notifications/show-desktop-notification.ts#L9-L40))
for "memory added" and "approval needed", a Memory list in Settings to remove entries and approve or
reject changes, and audit lines in `~/.organon/events.jsonl`.

**Known limits:** a resumed Claude chat keeps the system prompt recorded when it began (the SDK's
`snapshot` default), so new memory reaches it after compaction or in a new chat. The host cannot read
the renderer's fallback order, so stage 1 reviews on the chat's own provider with its small model.
Headless runs ignore a 9Router config's env. Whether `agy` reads `_meta` on `session/load` is
unverified. Replayed history did inflate the turn count: after the 2026-12-09 restart, a resumed
Digimark chat appended its 29 old prompts again within two seconds (`chat.db`, 20:08:14 to 20:08:16)
and a review ran with no new message; fixed in stage 1 tasks below.

## Stage 1 tasks

`C` = `https://github.com/viko-nexus/organon/commit`.

- [x] Store `~/.organon/memory/global.md` and `projects/<project-id>.md`, `§` entries, size caps
  (global 1,375, project 2,200 chars, Hermes' defaults), lock and re-read before each write; changes
  and removals kept in `pending.json` until approved. 2026-12-09,
  [`99a65fe6`](https://github.com/viko-nexus/organon/commit/99a65fe69).
- [x] Safety gate ported from Hermes `threat_patterns.py` (memory scope), plus provider key shapes
  and invisible Unicode; MIT notice added to `app/LICENSE.md`. 2026-12-09,
  [`99a65fe6`](https://github.com/viko-nexus/organon/commit/99a65fe69).
- [x] Trigger: every 10th user turn per chat (each prompt counted once; queued, discarded and
  parent prompts skipped), one review at a time per chat. 2026-12-09,
  [`99a65fe6`](https://github.com/viko-nexus/organon/commit/99a65fe69).
- [x] Review on the chat's own agent CLI, small model, tools off (`suggestionSafeArgs`), digest +
  last 24 messages, JSON proposals checked with zod; audit line `memory_reviewed` in
  `~/.organon/events.jsonl`; desktop notification "Memory updated" / "Memory needs your approval".
  2026-12-09, [`99a65fe6`](https://github.com/viko-nexus/organon/commit/99a65fe69).
- [x] Memory at chat start: Claude through the `systemPrompt.append` Organon already sends; Antigravity
  through `_meta.antigravity.systemPrompt.append` (the `agy` binary holds the error strings for this
  key); Codex through `CODEX_CONFIG={"developer_instructions": …}`, which codex-acp 2.1.0 passes to
  `thread/start`. 2026-12-09, [`99a65fe6`](https://github.com/viko-nexus/organon/commit/99a65fe69).
- [x] Settings › Memory: global and project entries with Remove, pending changes with Approve and
  Reject; 17 locales translated. 2026-12-09,
  [`25d7f387`](https://github.com/viko-nexus/organon/commit/25d7f3878).
- [x] Merged and installed: [#242](https://github.com/viko-nexus/organon/pull/242) merged as
  [`1a0e9b68`](https://github.com/viko-nexus/organon/commit/1a0e9b6876317aba9dbfda157d8a9609b0f0925a),
  force-installed at the owner's request 2026-12-09. The installed `app.asar` hash `38555c17…` matches
  the signed candidate; the local API and host `project.list` answered 200 at a recheck after 20:08.
  The installer's own check timed out: host-service started 22 minutes after the app (19:45 to 20:07),
  cause not proven. Desktop `tsc` was not run after the last `MemorySettings.tsx` change (low swap).
- [x] Hold rules fixed after the owner's first look at Settings › Memory:
  [#244](https://github.com/viko-nexus/organon/pull/244) merged as
  [`c18340fa`](https://github.com/viko-nexus/organon/commit/c18340fae) and installed 2026-12-09 20:25
  (asar `b65c870e…` matches the candidate; signature, local API and host PASS). A semicolon before a
  capitalised word no longer holds prose; a semicolon before a lowercase word, path or variable still
  holds it as a command. An addition that starts with a task verb and has no standing-rule word waits
  for approval as "Reads like a one-time task, not a standing fact".
- [x] Replayed history and near duplicates: a resumed chat's history is appended again on load
  without a `clientId` (live prompts always carry one: 361 of 361 in `chat.db` since 2026-12-08), so
  only prompts with a `clientId` count toward a review. An addition that shares half or more of the
  shorter text's words with a saved entry waits for approval as "Close to a saved entry: …"; the
  first reviews had saved three restated facts this way. Common words (owner, user, uses…) are left
  out and a hold needs three shared words. [#246](https://github.com/viko-nexus/organon/pull/246)
  merged as [`88641d6e`](https://github.com/viko-nexus/organon/commit/88641d6ed) and installed
  2026-12-09 20:50 (asar `4f881814…` matches the candidate; signature, local API and host PASS).
- [x] Desktop `tsc` on main after the Memory page changes: clean, exit 0, at
  [`21ea7d8e`](https://github.com/viko-nexus/organon/commit/21ea7d8e8) on 2026-12-10 (peak 3.2 GB).
- [x] **Superseded, not verified** (2026-12-13): the manual approval UI journey is replaced by
  [opt-in and recall acceptance](#approved-revision-memory-updates-in-chat). Fresh-chat recall
  remains open. The first recorded review added two entries and staged two on 2026-12-09.
- [x] Quota check before a review: the review is skipped, and `memory_review_skipped` is logged, when
  the provider's default account has a quota window at 100% in the cached usage reading (no extra
  provider call). A quota that cannot be read does not stop the review. Merged 2026-12-09 in
  [#248](https://github.com/viko-nexus/organon/pull/248), included in the verified
  [#277 installation](https://github.com/viko-nexus/organon/pull/279).

### Known limits after the review fixes (2026-12-09)

- **Codex `developer_instructions`:** codex-acp 2.1.0 sends `CODEX_CONFIG` as the `config` of
  `thread/start`, merged only with its own gateway and project-trust keys (`mergeGatewayConfig` in
  its `dist/index.js`). That config is a per-thread override of a single string key, so it most
  likely replaces a `developer_instructions` set in the owner's `~/.codex/config.toml` for chats
  that have memory. Codex itself ships as a compiled binary, so the merge rule could not be read
  from source and is unverified. The owner's `config.toml` has no `developer_instructions` today
  (checked 2026-12-09), so nothing is lost now. If one is added, join it into the memory text before
  launch.
- **Memory in the adapter's argv and environment:** the Codex memory travels in the adapter's
  environment and Claude's in the ACP message, not on disk. On this single-user Mac only the
  owner's own processes can read another process's environment, so this was not changed.
- **Turn counts:** the Rust host counts its chats' prompts from the journal
  ([review.rs L86-L90](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/memory/review.rs#L86-L90)). Node's in-memory
  count went with Node's chat runtime (D-128).
- **One memory review at a time** in the Rust host
  ([review.rs L39-L45](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/memory/review.rs#L39-L45)). A 10th turn
  that comes while another review runs is skipped; that chat is reviewed again at its next 10th turn.

**Migration boundary:** verify installed opt-in, chat notices, and recall here. Runtime injection
moved in [phase 20 step 6](phase-20-rust-agent-runtime.md#how). The Rust host reviews its own chats
since [#365](https://github.com/viko-nexus/organon/pull/365); skill learning was built in [phase 19 step 11](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order).

## Not verified

- Hermes' behaviour is read from code only; nothing was run.
- Codex and Antigravity reading the memory in a live chat (only the config keys were checked in
  their binaries and in codex-acp's source).
- Gemini, OpenCode and Pi chats get no memory in stage 1.
