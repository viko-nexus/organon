# Phase 19 · Agents and provider fallback the OpenBot way

**Status: approved 2026-12-12 ([D-91](../product/decisions.md#d-91--2026-12-12--agents-and-fallback-follow-openbot-in-the-rust-host)). Parts A and B are done: agents, their settings, and the fallback, which runs in the Rust host since [phase 20](phase-20-rust-agent-runtime.md#how). Part C, skills, and account pools (step 12) are done in the chats that Rust runs. Since phase 20 every chat runs in the Rust host, so Codex and Antigravity chats get the skill list ([native_chat.rs L2048-L2051](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat.rs#L2048-L2051)) and Codex chats can use an account pool ([pools.rs L40](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat/pools.rs#L40)). Open: the live checks in the installed app below, not verified.**
The owner asked on 2026-12-12 to study how [OpenBot](https://github.com/nightly-labs/openbot) sets
up and uses providers and agents (title, description, instructions, skills, memory, provider,
fallback), and to adopt it in Organon. Where the two conflict, OpenBot is the reference.

**License.** OpenBot is PolyForm Noncommercial
([LICENSE](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/LICENSE)).
Since [D-92](../product/decisions.md#d-92--2026-12-12--openbot-code-and-prompts-may-be-copied-settings-follow-openbot)
OpenBot code and prompts may be copied, with its LICENSE and `Required Notice:` lines beside them;
components are rebuilt with `@organon/ui` and icons drawn in Organon's Greek-symbol style.

`OB` below is `https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0`;
`OR` is `https://github.com/viko-nexus/organon/blob/e58ebd6d4`.

## How OpenBot works (read at commit 74c84ab)

| Concept | OpenBot | Evidence |
|---|---|---|
| Agent profile | `name`, `title`, `description`, `provider`, `model`, `reasoningEffort`, `providerAccountId`, `backupModels`, `usageLimitReturn`, `memory`. | [ipc-agents.ts L232-282](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/ipc-agents.ts#L232-L282) |
| Instructions | A file in the agent's own workspace (`AGENTS.md`), editable in settings or by the agent, injected up to 32,000 chars when the CLI does not read it. | [agents.md L1561-1600](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/agents.md#L1561-L1600) |
| Backup models | Per agent: `{automatic, order}`, at most 8 entries of provider, model, account and effort. | [ipc-agents.ts L137-146](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/ipc-agents.ts#L137-L146) |
| What moves an agent | A plan usage limit, and provider errors: rate limit, auth, billing, unavailable (5xx), network, timeout. | [turn-lifecycle.ts L211-223](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/turn-lifecycle.ts#L211-L223) |
| Order and holds | The first backup that is not the current model and not held. A failed model is skipped for 10 minutes; a usage limit is re-checked every 15 minutes. | [agent-service.ts L5366-5380](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5366-L5380), [usage-limit-gate.ts L11-17](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/usage-limit-gate.ts#L11-L17) |
| After work started | The turn continues on the backup with its work so far, for a usage limit and for the error causes above. | [turn-lifecycle.ts L3284-3293](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/turn-lifecycle.ts#L3284-L3293) |
| Ask first | With `automatic` off, the usage-limit card asks which backup to use. | [agent-service.ts L5366-5369](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5366-L5369) |
| Going back | `usageLimitReturn` remembers the model left; the agent returns when the hold ends and the usage read confirms it. A manual pick drops it. | [agent-service.ts L5068-5085](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent-service.ts#L5068-L5085) |
| Skills | Per agent, installed into the agent workspace's `.agents/skills` and `.claude/skills`; "skill learning" can write skills from the memory review. | [skills-and-plugins.md L8-31](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/skills-and-plugins.md#L8-L31) |
| Memory | Per agent, up to 64 entries; "essential" ones injected every turn, the rest searchable; a `remember` tool; a review every 20 turns by default. | [providers.md L208-260](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/providers.md#L208-L260) |
| Delegation | `list_agents` and `send_message` tools; an agent hands work outside its profile to a teammate. | [agents.md L1020-1034](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/docs/architecture/agents.md#L1020-L1034) |

## Organon today (commit e58ebd6d4)

- **Fallback moves only on a usage limit**: Claude's `rate_limit_info.status == "rejected"` or the
  CLI's text ([usageLimit.ts L11-34](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/chat-runtime/src/harness/usageLimit/usageLimit.ts#L11-L34)).
  Auth, 429, 5xx, network and timeout errors stop the chat.
- **The move runs in the renderer**, in a `SessionView` effect
  ([SessionView.tsx L783-848](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/hooks/usePaneRegistry/components/ChatSession/components/SessionView/SessionView.tsx#L783-L848)).
  Unverified: whether a chat whose pane is not on screen moves at all.
- **One global order** for every chat (D-88), with only an on/off switch; no ask-first mode and no
  return to the original provider.
- **A move starts a new provider session** with a transcript handoff of up to 36,000 chars
  ([session-handoff.ts L148-172](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/shared/src/session-handoff.ts#L148-L172)).
  OpenBot keeps the same agent and chat; Organon pays the handoff tokens on every move.
- **Roles** (phase 4) are Claude-only terminal agents in `~/.claude/agents/<role>.md`, with a
  description and persona but no title, provider or model; chat does not carry them.
- **Memory** is global plus per project, reviewed every 10 prompts (D-86, D-89); no per-agent layer.

## Review of the adoption (my own read)

1. **Fallback first, profile second.** The fallback is the part the owner likes most, and it is
   self-contained. The agent profile depends on roles reaching chat, which they do not today.
2. **The move must leave the renderer.** Per-role orders, background chats and the memory review's
   provider choice (D-90 limit) all need the order and the decision on the host. Hard rule 7 puts
   new host logic in the Rust host; the owner confirmed that (D-91).
3. **Instructions and skills cannot live in the workspace folder.** OpenBot gives each agent its own
   workspace. Organon's workspace is the owner's project folder (D-83), so an agent's `AGENTS.md`
   or `.claude/skills` there would edit the owner's repos. Keep them under
   `~/.organon/agents/<role>/` and inject them, the way memory is injected
   ([inject.ts L5-25](https://github.com/viko-nexus/organon/blob/e58ebd6d4/app/packages/host-service/src/memory/inject.ts#L5-L25)).
4. **Error fallback needs holds, or it bounces.** A 10-minute skip per failed entry, one rerun per
   message per entry, and an auth failure holding the whole login, as OpenBot does.
5. **Going back costs a handoff each time.** It should be a setting, on by default only if the owner
   accepts the token cost.
6. **Continuing after work can repeat a tool step.** The handoff already asks the agent to check git
   and file state first; keep that and show the move line.

## Second review, 2026-12-12: settings design and skills

The owner added on 2026-12-12 that OpenBot's **settings design and layout** for providers, agents
and skills, and its **logic for skills**, must come to Organon too (D-92).

**What can be copied.** Two facts limit copying to text and plain logic:
- OpenBot's UI is SolidJS 2 with Kobalte and `lucide-solid`, not React
  ([package.json L42, L80, L793](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/package.json#L793)), so no `.tsx` file fits Organon's React app.
- OpenBot's backend is built on the `effect` library
  ([local-skill-library.ts L8](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/main/local-skill-library.ts#L8)); Organon has no `effect`
  dependency, and the host logic goes to Rust anyway (D-91).

So we copy prompts, English copy, limit values and small plain-TS helpers, and rebuild every page in
React with `@organon/ui` and every host part in Rust.

### OpenBot's settings layout

| Surface | Layout | Evidence |
|---|---|---|
| Settings nav | Groups with labels; "Providers" on top, then the **Agents** group (Agent defaults, Memory, …). Every row saves at once; only one page has an "Unsaved changes" bar. | [ServerSettingsModal.tsx L294-314](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/renderer/src/features/servers/ServerSettingsModal.tsx#L294-L314) |
| Providers list | "Default provider" card, then **Connected** (search, "Update all") and **Other providers**; each row: logo, name, summary, status badge, chevron. | [ProviderSettingsPage.tsx L294-419](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/settings/ProviderSettingsPage.tsx#L294-L419) |
| Provider detail | Header with status and "N agents use it" → **Accounts** (add, pool switch, Fill first / Spread, account rows with ⋯ menu and low-usage badge) → API key → Runtime and Diagnostics → Models → Use → Delete. | [ProviderSettingsPage.tsx L553-672](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/settings/ProviderSettingsPage.tsx#L553-L672) |
| Custom providers | Endpoints list and a dialog (ID, name, base URL, key, models, headers, presets). | [CustomProviderDialog.tsx](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/custom-providers/CustomProviderDialog.tsx) |
| Agent settings | A side panel **next to the chat**, not a Settings page: avatar, Name (80), Title (120), Description (2,000); groups **Brain** (provider, model, account, effort; Backup models), **Knows** (Instructions, Memories, Skills, Files), **Does**, **Rules** (Permissions, Advanced). | [AgentSettingsPanel.tsx L1001-1430](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/conversation/AgentSettingsPanel.tsx#L1001-L1430), [agentSettings.ts L102-105](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/i18n/src/messages/en/agentSettings.ts#L102-L105) |
| Backup models | Subpage: "Ask before switching" switch, numbered order (≤ 8) with Up, Down, Remove and a skip reason per entry, "Add backup model". | [BackupModels.tsx L227-407](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/conversation/BackupModels.tsx#L227-L407) |
| Instructions | Read view, then Edit with explicit Save/Cancel, 32,000 limit, conflict message if the agent changed the file. | [AgentInstructionsView.tsx L92-263](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/ui/src/features/conversation/AgentInstructionsView.tsx#L92-L263) |
| Skills | Dialog from the agent's Knows row: All / Local / Enabled tabs, Create skill, rows with a switch and ⋯ (Update, Repair, Uninstall), limit notice of 32. | [AgentSkillsModal.tsx L351-680](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/renderer/src/features/conversation/AgentSkillsModal.tsx#L351-L680) |
| Memory | Cards **Memories** (limit, review interval) and **Learning** (Skill learning: Automatic / Ask first / Off). | [ServerMemorySection.tsx L33-78](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/renderer/src/features/servers/ServerMemorySection.tsx#L33-L78) |

### OpenBot's skill logic

- **Format**: a folder with `SKILL.md` (Agent Skills spec), `name` = folder name, description ≤ 1,024.
- **Per agent**: copied into the agent workspace's `.agents/skills` and `.claude/skills`
  ([agent-providers.ts L51](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/agent-providers.ts#L51)), with a lock file of
  hashes; disabled skills move aside; at most **32** per agent
  ([input-limits.ts L24](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/packages/contracts/src/input-limits.ts#L24)); a user-changed copy is
  never overwritten or deleted.
- **Revisions**: an immutable local library; `revise` needs the expected revision.
- **How each CLI sees them**: Codex reads `.agents/skills`; Claude gets a local plugin whose `skills`
  link points at the folder; Antigravity gets a list (name, short description, `SKILL.md` path) in
  its instructions ([developer-instructions.ts L767-788](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/developer-instructions.ts#L767-L788)).
- **Skill learning** rides on the memory review: one skill per review, update before create, a
  writer prompt (description ≤ 500, body ≤ 12,000), secret redaction, Automatic / Ask first / Off
  ([skill-learning.ts L56-108](https://github.com/nightly-labs/openbot/blob/74c84ab77350f725f5fbe20bb7df2f75e31a56c0/src/backend/agent/skill-learning.ts#L56-L108)).

### Organon today, for the same parts

- Settings: Providers ([providers/page.tsx](https://github.com/viko-nexus/organon/blob/2cafaf39e/app/apps/desktop/src/renderer/routes/_authenticated/settings/providers/page.tsx#L23-L60))
  shows the global fallback list and the usage cards; Agents
  ([V2AgentsSettings.tsx](https://github.com/viko-nexus/organon/blob/2cafaf39e/app/apps/desktop/src/renderer/routes/_authenticated/settings/agents/components/V2AgentsSettings/V2AgentsSettings.tsx#L93))
  mixes roles and CLI presets; Memory has the approval queue. No skills page.
- Skills are global: bundled skills go to `~/.claude/skills/organon/` and `~/.agents/skills/`
  ([managed-skills.ts L400-551](https://github.com/viko-nexus/organon/blob/2cafaf39e/app/packages/agent-setup/src/managed-skills.ts#L400-L551));
  no per-agent store, lock, revisions or limit.
- The Rust host already has agent and role procedures to build on
  ([procedures/mod.rs L342-354](https://github.com/viko-nexus/organon/blob/2cafaf39e/app-rs/crates/host/src/procedures/mod.rs#L342-L354)).

### My review of these findings

1. **Agent files stay out of project folders** (D-83 wins over OpenBot): instructions and skills
   live in `~/.organon/agents/<agent>/` (`instructions.md`, `skills/`, `skills-lock.json`).
2. **Claude per-agent skills are the riskiest part.** OpenBot passes a local plugin through the
   Claude SDK `plugins` option; whether Organon's ACP adapter passes `plugins` on is unverified. If it
   does not, Claude gets the skill list in its instructions, which the model may ignore. Step 9 starts
   with a small proof.
3. **OpenBot's marketplace is served by `openbot.run`**; Organon will not call it. Organon's own
   plugin marketplace stays the catalog.
4. **Account pools and usage-read pacing** are OpenBot logic too; they come after the fallback,
   because they need per-account usage reads on the host.
5. **The Greek icon style was not defined** (a first set is now drafted, D-93): the only drawing was the lyre mark in
   [docs/brand/README.md](https://github.com/viko-nexus/organon/blob/2cafaf39e/docs/brand/README.md). It has to be set before the first page.

## Steps (one PR each, in order)

Host steps are Rust (D-91). Each step gets its tests and one review round; each UI step is checked
in the dev app.

**A. Agents and fallback (host)** (D-95: steps 2 to 5 below are historical requirements;
track and close their implementation only in [phase 20 step 5](phase-20-rust-agent-runtime.md#how).
Backup-model settings in step 8 are shipped, not proof of runtime fallback. Steps 2 to 5 and the
one-time seeding were built there on 2026-12-16, [#350](https://github.com/viko-nexus/organon/pull/350).)
1. [x] (2026-12-12, [#258](https://github.com/viko-nexus/organon/pull/258); chat binding and seeding moved to step 2) Agent store in the Rust host: `name`, `title`, `description`, provider, model, effort, account,
   `backupModels {automatic, order ≤ 8}`, `access`, `busyMessageMode`; a default agent whose order is
   copied once from today's global list; each chat records its agent.
2. [x] **Moved, not shipped** (2026-12-12): Move decision in the Rust host: holds (limit re-checked every 15 min, failed entry skipped
   10 min, failed login held), one rerun per message per entry, next ready backup.
3. [x] **Moved, not shipped** (2026-12-12): Fallback on provider errors (rate limit, 5xx, network, timeout, auth, billing).
4. [x] **Moved, not shipped** (2026-12-12): Continue after work: the handoff carries the last steps.
5. [x] **Moved, not shipped** (2026-12-12): Go back after the reset.

**Step 1 design (2026-12-12, approved by the owner, built in [#258](https://github.com/viko-nexus/organon/pull/258))**
- **Storage** (replaced 2026-12-12 by D-94: one row per agent in the `agent_profiles` table,
  shaped as OpenBot's `projection_agents`, with OpenBot's field names `reasoningEffort` and
  `providerAccountId`; done in [#261](https://github.com/viko-nexus/organon/pull/261)). First design: files, no host database table. One folder per agent, `~/.organon/agents/<id>/`, with
  `agent.json` (name, title, description, provider, model, effort, account, `backupModels`, `access`,
  `busyMessageMode`); later steps add `instructions.md` and `skills/` beside it. This is OpenBot's
  per-agent folder, kept out of project folders (D-83), and needs no migration of `host.db`.
- **Default agent** `default`: made on first read. Its backup order is copied once from today's
  global fallback list; the host cannot read the renderer's storage, so the renderer sends the list
  once (`agents.seedDefault`).
- **Chat binding**: one new nullable column `agent_id` on `chat_sessions_local` (chat-runtime
  migration 0005); a chat without one uses `default`. Moved to step 2, its first reader, together
  with the renderer's one-time `seedDefault` call.
- **Procedures** `agentProfiles.list`, `.get`, `.create`, `.update`, `.delete` and `.seedDefault`
  (`agents.*` is taken by `agents.run`), answered by the Rust host. host-service declares them only for the typed
  client (zod input, no logic) and answers `NOT_IMPLEMENTED` if the Rust host is off. This is the
  first procedure with no TypeScript original; it follows hard rule 7.
- **Limits** copied from OpenBot: name 80, title 120, description 2,000, at most 8 backups.
- **Tests**: Rust unit tests for the store (create, update, limits, default seeding, a broken
  `agent.json` is reported, not overwritten) and one host-service test for the declaration.
- Nothing changes on screen yet; the fallback still runs the old way until step 2.

### B. Settings design
6. [x] **Settings shell.**
   - [x] Greek icons and Agents navigation group, 2026-12-12 ([#264](https://github.com/viko-nexus/organon/pull/264)).
   - [x] Shared link group/row, navigation row styling and active-page semantics, detail header,
     and breadcrumb wired and verified in source, 2026-12-13. Six targeted component/grouping tests
     and desktop typecheck passed. Local change; no PR link yet.
   - [x] Verified in an isolated dev app, 2026-12-13: the Settings navigation opened Providers,
     typing Claude filtered the group links, and the Claude detail showed its own heading and a
     breadcrumb back to the provider list. The return link worked. Dev process stopped; production
     desktop API remained HTTP 200. Local evidence; no PR link yet.
7. [x] (first part 2026-12-12, [#265](https://github.com/viko-nexus/organon/pull/265): the list with Connected / Other and search, a page per provider with its accounts; second part 2026-12-12, [#266](https://github.com/viko-nexus/organon/pull/266): Runtime (CLI path, version, floor, fix command, answered by the Rust host as `providers.diagnostics`) and Models cards; removing an account already sits on the page, so delete comes with custom providers; third part 2026-12-12, [#268](https://github.com/viko-nexus/organon/pull/268): custom providers (Claude Code with an Anthropic-compatible endpoint, key in the macOS Keychain, D-96) with add and remove, and 9Router in that list; default provider row and fallback switch removal: [#269](https://github.com/viko-nexus/organon/pull/269)) Providers page: list (default provider, Connected / Other, search, status) and detail
   (accounts, diagnostics, models, use, delete), reusing today's usage data; custom providers and
   where 9Router goes.
   - [x] Follow-up 2026-12-20 (owner report): a custom provider shows as its own entry in the
     chat's provider picker (`custom:<configId>`, its own model, never picked automatically:
     not the new-chat default, a backup or an automatic fallback), can be renamed on the
     Providers page, and is never taken for 9Router (Rust `is_nine_router` too). A local
     endpoint such as LM Studio has no quota reading, so it gets no usage ring.
8. **Agents page and shared chat panel (D-93).**
   - [x] Agent list, avatar, Name/Title/Description, Brain picker, create and delete, 2026-12-12
     ([#272](https://github.com/viko-nexus/organon/pull/272)).
   - [x] Chat title actions: Chat with an agent and Agent settings, 2026-12-12
     ([#273](https://github.com/viko-nexus/organon/pull/273)).
   - [x] Per-agent backup models with Ask before switching, 2026-12-12
     ([#274](https://github.com/viko-nexus/organon/pull/274)).
   - [x] Instructions, Rules and the migration of the five terminal roles, 2026-12-16, in
     [phase 20 step 6a](phase-20-rust-agent-runtime.md#how) ([#351](https://github.com/viko-nexus/organon/pull/351)).

### Decided: the phase 4 roles become agents in phase 20 (2026-12-12)

**Done 2026-12-16** ([#351](https://github.com/viko-nexus/organon/pull/351)). The rest of this section is the proposal as it
was decided.

Then (D-20) the five roles (Developer, Product, Business Analyst, Tester, Deployer) are Claude
Code agents: an agent file `~/.claude/agents/<role>.md` (instructions), a rules file
`roles/<role>.settings.json` (permissions; the Deployer stops for a yes), and a role row under the
Claude provider ([roles.rs](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/crates/host/src/procedures/roles.rs),
[claude_roles.rs](https://github.com/viko-nexus/organon/blob/8215efcd3e/app-rs/crates/host/src/procedures/claude_roles.rs)),
launched in a terminal as `claude --agent <role>`.

Proposed mapping, after OpenBot's agent fields:

| Role today | Agent |
|---|---|
| Role name and its one-line purpose | Name and Title |
| `agents/<role>.md` body | Instructions (built in phase 20, when chats can take them) |
| `roles/<role>.settings.json` permissions | Rules › Permissions (phase 20) |
| Provider = Claude | Brain: Claude, model and effort as today |
| Terminal launch `claude --agent <role>` | Not a row any more (answer 1 below); the files stay, so it still runs by hand |

Recommendation: move them **in phase 20**, together with Instructions and Rules. A "Developer"
agent made now would carry only a name, and a chat with it would not follow the Developer
instructions, which would mislead. Until then the roles keep working as they do.

Answered by the owner on 2026-12-12 ([D-98](../product/decisions.md#d-98--2026-12-12--the-phase-4-roles-become-agents-in-phase-20)):
1. After the move, the role rows under the Claude provider are **removed**.
2. The Deployer's stop-for-a-yes applies **in chat too**, not only in its terminal.
3. The five roles stay as they are (not changed by the owner's answer).

### C. Skills
9. [x] Per-agent skill store in Rust (`skills/`, lock with hashes, disabled, limit 32, keep user
   changes) and making each CLI see it. Built 2026-12-17 ([#376](https://github.com/viko-nexus/organon/pull/376)); since phase 20 every chat
   runs in Rust and gets the skills ([native_chat.rs L2048-L2051](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat.rs#L2048-L2051)). The live use checks below stay open.
   - [x] Claude plugin transport proof, 2026-12-13: installed [#306](https://github.com/viko-nexus/organon/pull/306)
     runs Claude ACP 0.107.0. A disposable `_meta.claudeCode.options.plugins` entry reached the
     synthetic CLI as `--plugin-dir`. This proves argument forwarding, not live skill discovery.
   - [x] Carry Organon profile identity to the host when opening and resuming chat (2026-12-13,
     [#307](https://github.com/viko-nexus/organon/pull/307)). `agentProfileId` is separate from `agentConfigId`,
     persists in the chat row, and reaches the harness factory. The Node runtime rejects changes
     to an existing profile binding before reattaching or creating a session, with or without a
     replacement session ID. Legacy chats reopen without taking on a new profile. The Rust reader
     works before and after the additive migration. This does not install or discover skills.
   - [x] The store, 2026-12-17 ([#376](https://github.com/viko-nexus/organon/pull/376)). Each agent has `skills/`, `skills-disabled/` and
     `skills-lock.json` in `~/.organon/agents/<id>/`, never in a project (D-83).
     - `agentProfiles.listSkills`, `installSkill` (from a folder on this Mac; the same name updates),
       `setSkillEnabled` and `removeSkill`, answered by the Rust host and used by the Skills dialog (step 10).
     - The lock holds a hash of each installed file, so a skill shows as installed, modified, in need
       of repair, or the agent's own (not installed by Organon). A modified or own one is replaced or
       removed only with a yes, and stays on disk when its agent is deleted.
     - Refused with the reason: a `SKILL.md` without a valid name and description, links, more than
       200 files or 10 MB, and a 33rd skill.
   - [x] Chats get the skills that are on, when they start or reopen, 2026-12-17 ([#376](https://github.com/viko-nexus/organon/pull/376)). Claude gets the
     agent's folder as a plugin and lists them as `agent:<name>`. Codex and Antigravity get a list of
     names, descriptions and paths in their instructions, which the model may ignore. OpenCode takes
     no instructions, so it gets no skills either.
     - Only for chats that Rust runs. Antigravity and Codex still run in Node, where an agent has no
       skills; they get them once their names are on the switch.
       Closed 2026-12-31: Codex and Antigravity run in Rust since phase 20 ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch), [D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)), and get the list ([native_chat.rs L2048-L2051](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat.rs#L2048-L2051)).
   - [x] Real Claude finds an agent's skill and not one that is off, 2026-12-17: CLI 2.1.326, through the
     Rust host, on an empty profile and without a prompt (`real_claude_finds_the_skills_of_its_agent`).
     That Claude also uses the skill when a task matches was not checked.
   - [x] #376 installed 2026-12-17 10:20 WITA (commit `91aed43e4f`): signature, bundle hashes, local API,
     chat sessions and profile migration passed, and the installed host answers `listSkills`; the
     installed UI was not checked. Its rollback bundle is deleted since #378.
   - [ ] Claude uses a skill of its agent in the installed app when a task matches. Not verified
     as of 2026-12-31.
   - [ ] Codex (after 2026-12-22) and Antigravity (after 2026-12-19) use a skill from the list. Not
     verified as of 2026-12-31.
10. [x] Skills dialog, local library and `skill-creator`, in two pull requests.
   - [x] The dialog, 2026-12-17 ([#378](https://github.com/viko-nexus/organon/pull/378)). The agent panel, in Settings and in a chat, has a Skills section
     that shows how many are on and opens the dialog: All / Enabled, a switch and Remove on each row,
     and Add from folder, which also updates and repairs.
     - Simpler than OpenBot: no ⋯ menu. Update and Repair are both "add the folder again", since the
       store does not record where a skill came from.
     - Replacing a skill changed by hand, and every removal, asks first. The host answers
       `PRECONDITION_FAILED` when it needs that yes.
     - Checked by clicking through a dev app with the Rust host: add, refusals, switch, hand edit,
       replace, repair, remove, the limit of 32, and the panel inside a chat. Only the macOS folder
       picker was replaced by a fixed answer.
     - Also fixed: Escape in any dialog in Settings closed the dialog and left Settings too.
   - [x] #378 installed 2026-12-17 11:32 WITA (commit `052da141df`): signature, bundle hashes, local API,
     chat sessions and profile migration passed; the dialog was not checked in the installed app.
     Its rollback bundle is deleted since #380.
   - [x] Create skill, the library with revisions, and `skill-creator`, 2026-12-17 ([#380](https://github.com/viko-nexus/organon/pull/380)).
     - The library is `~/.organon/skill-library/<name>/<revision>/`, kept by the Rust host
       (`skillLibrary.list`, `get`, `write`, `saveFolder`, `remove`). A saved revision does not change.
       A save names the revision it started from and is refused when that is not the latest.
     - The dialog has a Library tab: Create skill and Edit in a form, every version with its date,
       Add, Update or go back to an older version for this agent, and Delete. Editing keeps the
       skill's other files and what else the top of `SKILL.md` says.
     - `organon skills library list`, `read`, `save` and `add` do the same for an agent. A chat knows
       its agent by `ORGANON_AGENT_PROFILE_ID`. The bundled `skill-creator` skill explains the
       commands; its text is adapted from OpenBot, with the notice beside it (D-92).
     - An agent's copy that was changed by hand or does not come from the library is replaced only
       with the owner's yes; the CLI refuses it.
     - Saving over a version that someone else saved meanwhile asks first and keeps both. A version
       damaged on disk shows what is wrong, and the others stay usable.
     - Different from OpenBot: Create skill is a form, not a chat with `skill-creator`, because
       Settings has no chat; asking an agent in a chat works as well. The tab is called Library, not
       Local. Revisions are plain folders, not zip files, and skills have no icon.
     - A skill added with Add from folder goes to the agent only and has no history.
     - Checked by clicking through a dev app with the Rust host (37 checks), and with the CLI against
       it. Not checked: an agent writing a skill by itself in a chat, which costs a prompt.
   - [x] #380 installed 2026-12-17 16:39 WITA (commit `c8ae7a11e5`): signature, bundle hashes, local API,
     chat sessions and profile migration passed; the Library tab was not checked in the installed app.
     Its rollback bundle is deleted since #381.
11. [x] Memory review and skill learning in the Rust host.
    - [x] Memory review moves to the Rust host (D-93), same behaviour as D-89: done 2026-12-17 for the
      chats Rust runs ([#365](https://github.com/viko-nexus/organon/pull/365)).
    - [x] Skill learning (Automatic / Ask first / Off) with OpenBot's prompts, 2026-12-17 ([#381](https://github.com/viko-nexus/organon/pull/381),
      [D-109](../product/decisions.md#d-109--2026-12-17--agents-learn-skills-when-the-owner-lets-them)).
      - The control is Settings › General, below the memory switch; it starts Off.
      - After the memory review of every tenth prompt, a second question looks for one lesson for a
        skill of the chat's agent. It runs on the chat's own CLI and account, and not at a usage limit.
      - Ask first: the chat shows the lesson with a Save button. Automatic: the skill is saved at once
        and the chat says which one. A second run writes the text, and the result is the next revision
        in the library, so every earlier version stays.
      - Left alone: a skill that is off, was changed by hand, or is not at its latest version; a rewrite
        that drops a quarter of the skill; and text that the memory safety check refuses. Automatic
        also saves no link that the owner did not write; the chat then offers the skill instead.
      - Agents that share a skill each keep their own version: when one learns, the others stay where
        they are until the owner updates them in the Library tab.
      - Different from OpenBot: a question of its own, so the memory review stays as it was and can be
        off while learning is on; skills are named, not numbered.
      - Only chats with an agent that the Rust host runs.
      - Checked by clicking through a dev app with the Rust host: the three choices, an offer that is
        saved and stays saved after a reload, and an offer that can no longer be saved. The lines in
        the chat were put there by hand, and a stand-in CLI wrote the skill. Not checked: a real
        model's answer, which costs a prompt.
    - [x] #381 installed 2026-12-17 22:31 WITA (commit `d1f8ca016c`): signature, bundle hashes, local API,
      chat sessions and profile migration passed; the setting was not checked in the installed app.
      Its rollback bundle is deleted since #383.

### D. Later
12. [x] Account pools (Fill first / Spread) and usage-read pacing, 2026-12-17 ([#383](https://github.com/viko-nexus/organon/pull/383),
    [D-110](../product/decisions.md#d-110--2026-12-17--chats-can-share-the-accounts-of-a-provider)).
    - The control is on the provider's page (Settings › Providers › Claude), above its accounts, when
      it has two or more of them:
      **Pool accounts**, then Fill first or Spread. It starts Off. An account's menu leaves it out of
      the pool or puts it back. With Fill first a badge shows which account new chats use now.
    - Fill first uses one account until it is nearly spent (85% of a 5-hour limit, 95% of a weekly
      one), then the account whose limit resets first. Spread gives a chat the account with the most
      room left per chat, and moves it only when another has a quarter more.
    - A chat changes account before a prompt, never during one, and keeps its conversation. At a usage
      limit or a provider error the pool's other accounts come first, then the agent's backup models.
    - A chat whose account the owner picked by hand stays on it until a limit or an error.
    - The setting is kept in `~/.organon/account-pools.json` by the Rust host (`accountPools.get`, `set`).
    - Usage reads: after a refusal (429 or 5xx) the next read of that account waits 5 minutes, then
      twice as long each time, up to an hour. Refresh does not skip the wait.
    - A pool that is turned off keeps its choices for the next time.
    - Limits: only chats that the Rust host runs, so then Claude; Codex followed when it went on the
      switch (now every chat runs in Rust; Claude and Codex pool, [pools.rs L40](https://github.com/viko-nexus/organon/blob/744c045feb/app-rs/crates/host/src/native_chat/pools.rs#L40)). Antigravity has no pool, as in OpenBot. Terminals, memory reviews and skill learning keep
      the default account. Each move loses the provider's prompt cache. A limit of one model holds the
      whole account until its reset. Which accounts are held is forgotten on a restart.
    - Different from OpenBot: an account that is all spent is never picked; two folders of one account
      count as one; and when all are nearly full a chat stays unless another has 5% more left.
    - Checked: host tests with a stand-in agent and two logins, and clicking through a dev app with
      three stand-in logins (on, Spread, leave out, put back, off and on again). Not checked: real
      accounts near a limit, which costs quota.
    - One independent review found nine problems, the worst a chat that could change accounts in a
      circle when the pool's choice was gone. All nine are fixed.
    - [x] #383 installed 2026-12-17 23:37 WITA (commit `6e28f317cd`): signature, bundle hashes, local API,
      chat sessions and profile migration passed. Its rollback bundle (#381) was removed in a later
      cleanup (checked 2026-12-31).
    - [ ] Looked at in the installed app, and a move between two real accounts seen. Not verified as
      of 2026-12-31.
13. [x] **Moved, not started** (2026-12-12): Delegation is tracked in [phase 21](phase-21-team-chat.md), team chat (D-97).

Not planned: a per-agent memory layer (D-91 item 4); OpenBot's marketplace service.

## Questions for the owner (answered 2026-12-12, D-91)

1. Fallback order per agent, exactly as OpenBot.
2. Go back after the reset: yes.
3. Continue after work: yes.
4. Memory review stays every 10 prompts.
5. The fallback lives in the Rust host.

## Questions for the owner, round 2 (answered 2026-12-12, D-93)

1. Agent settings: both, a side panel next to the chat and a Settings › Agents page.
2. Greek icons: draw a first set for review first (draft in
   [docs/brand](../brand/README.md#icons-approved-2026-12-12)).
3. The memory review moves to the Rust host, and skill learning is built there.
