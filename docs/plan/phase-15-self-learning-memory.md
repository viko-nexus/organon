# Phase 15 · Self-learning memory, after Hermes Agent

**Status: approved 2026-12-03 (D-86); stage 1 changed to an automatic review on 2026-12-06 (D-89).** The owner asked to study how
[Hermes Agent](https://github.com/nousresearch/hermes-agent) updates its own memory when something
should be improved, so Organon's agents get smarter over time, and to record it as a plan first.
Nothing is built yet.

Source read: hermes-agent at
[`82d59654`](https://github.com/nousresearch/hermes-agent/tree/82d59654ddc805afa47f9a05fdb413fd0e07e186)
(cloned read-only to `~/.organon/scratch/research/hermes-agent`; nothing from it was run). Below,
`H` = `https://github.com/nousresearch/hermes-agent/blob/82d59654ddc805afa47f9a05fdb413fd0e07e186`.

## What Hermes does

| Part | How | Evidence |
|---|---|---|
| License | MIT, "Copyright (c) 2025 Nous Research". Porting code is allowed if the notice goes with it (add it next to ours in `app/LICENSE.md`, hard rule 3). | [LICENSE](H/LICENSE#L1-L21) |
| Storage | Two plain files, `MEMORY.md` (agent notes) and `USER.md` (user profile), entries split by a `§` line, capped at 2,200 and 1,375 characters. Every write locks, rereads, changes and writes back. | [memory_tool_store.py L26](H/tools/memory_tool_store.py#L26), [L353-L401](H/tools/memory_tool_store.py#L353-L401), [config_defaults.py L1260-L1274](H/hermes_cli/config_defaults.py#L1260-L1274) |
| Tool | One `memory` tool: target `memory` or `user`, a batch of `add`/`patch`/`remove`; the cap is checked on the end result. A success reply says "do not repeat it"; three failed retries in a turn stop the attempts. | [memory_tool.py L373-L438](H/tools/memory_tool.py#L373-L438), [memory_tool_store.py L186-L221](H/tools/memory_tool_store.py#L186-L221) |
| Rules for the model | Save only facts that apply to every session; write facts, not instructions ("User prefers concise responses", not "Always respond concisely"); task know-how goes into skills. | [prompt_builder.py L195-L233](H/agent/prompt_builder.py#L195-L233) |
| Trigger | After the reply, a forked copy of the agent reviews the chat: every 10 user turns for memory, every 10 tool steps for skills; a counter resets when the agent saved on its own. It sees a digest of older turns plus the last 24 messages, has at most 16 steps and only the memory, skill and read tools. About 30K tokens per review. | [turn_context.py L818-L827](H/agent/turn_context.py#L818-L827), [turn_finalizer.py L634-L648](H/agent/turn_finalizer.py#L634-L648), [background_review.py L408-L438](H/agent/background_review.py#L408-L438) |
| Review prompts | "Save only facts GROUNDED in this conversation"; never turn a one-off request into a standing preference; user corrections ("stop doing X") are first-class skill signals; patch the skill in use before creating a new one; do not capture setup errors, one-off stories or unsolved failures. | [background_review.py L446-L655](H/agent/background_review.py#L446-L655) |
| Safety | Exact duplicates refused; every write scanned for prompt injection, secrets and invisible Unicode, and a flagged entry shows as `[BLOCKED]` in the prompt; the unattended review may only add, its patch/remove wait for the user's approval; text telling the agent to edit `AGENTS.md`/`CLAUDE.md` is blocked. | [threat_patterns.py L68-L160](H/approval/threat_patterns.py#L68-L160), [memory_tool.py L179-L219](H/tools/memory_tool.py#L179-L219) |
| Reuse | Memory is frozen into the system prompt at session start (keeps the prompt cache); skills are listed by name and loaded on demand; a curator archives unused skills after 30 days. | [memory_tool_store.py L655-L681](H/tools/memory_tool_store.py#L655-L681), [curator.py L210-L264](H/agent/curator.py#L210-L264) |

## What fits Organon

Organon does not own its agents' loop (Claude Code, Codex and Antigravity run as their own CLIs),
and Claude Code already has memory files and skills in the same shape as Hermes'. So Organon takes
the **trigger, the review prompts and the safety gate**, not Hermes' storage or its fork code.

| Stage | What | Where |
|---|---|---|
| 1 | An automatic review, as in Hermes (D-89): after every 10 user turns the host builds a shortened transcript (digest + last 24 messages), sends one review request with the adapted Hermes prompt on a cheaper model with quota, and gets proposals as JSON. Every proposal goes through the safety gate (duplicates, size cap, injection, secrets and invisible-Unicode scan). Additions are saved at once and shown to the owner, who can remove them; changes and removals wait for approval. Memory goes to the agent when a chat starts. Logged in `~/.organon/events.jsonl`. | host-service `chat-v3` turn-completed events ([journal.ts L102](https://github.com/viko-nexus/organon/blob/87bc62c25e6979081fc0508c6c4f10b4ea20a95d/app/packages/chat-runtime/src/journal/journal/journal.ts#L102)), a port of `MemoryStore` and `threat_patterns` to TypeScript, a notice in the app |
| 2 | Tuning from real use: interval, token budget, notice wording. | same |
| 3 | Skill review: corrections and fixed workflows become patches to skills in `~/.claude/skills`, with a change log, rollback and approval. | host-service, skills folder |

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

## Not verified

- How each provider (Claude Code over ACP, Codex, Antigravity) can take extra memory at chat start
  without editing files in the repository.
- Whether Codex and Antigravity read an import line in their instruction files.
- Hermes' behaviour is read from code only; nothing was run.
