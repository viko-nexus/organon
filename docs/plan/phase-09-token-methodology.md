# Token methodology: measure, slim, guide

**Status: done 2026-12-29** (install-644). Agreed 2026-11-25. Organon saves tokens with its own features, measured on its own data, instead
of bundling outside tools ([D-64](../product/decisions.md)). Performance comes first: nothing below
runs unless a page is open or a button is used.

## What the data says (this Mac, 7 days to 2026-11-24)

From the usage history (`usage.history`, 7 days):

| Tokens | Count |
|---|---|
| Read from cache | 7,086M |
| Written to cache | 71.6M |
| Output | 20.5M |
| Uncached input | 0.1M |

- **98.7% of tokens are the chat context read again.** Every step of a chat (each tool call)
  re-reads the whole conversation from cache.
- **One long chat** (app-inventaset, 2026-11-22 to 11-24) made 2,828 model calls for 30 prompts,
  at about 490K tokens each (its own transcript).
- **Cache writes** are about a fifth of the estimated cost, by Organon's price table. That is a rough
  estimate: the split between 5-minute and 1-hour writes was not checked. A write happens when the
  cache expires, for example after a chat sits idle, and the whole context is written again.
- **Output trimming is small:** rtk reports 610.9K tokens saved over all its use (`rtk gain`).

So the cost is **context size × steps**. That is what this methodology targets.

## 1. Measure

The base of everything else. Without these numbers no saving can be shown.

- Per session and per workspace or project, on the Usage pages:
  - **context per step**: average tokens read per model call;
  - **steps per prompt**: model calls per prompt the owner typed. Claude only, since only
    Claude transcripts are counted for prompts so far;
  - **cache writes**: their share of the estimated cost.
- A daily **context-per-step** series on a project's page, to see the trend week by week.
- All from the transcripts Organon already reads for usage; no new tool, no background work.

- [x] Context per step, steps per prompt and cache-write share per workspace, with a daily trend
      and per-session figures (2026-11-25, [#120](https://github.com/viko-nexus/organon/pull/120)). Installed after the Milestone A trial.

## 2. Slim the context

- [x] **Token hint and "Continue in a new chat"** (2026-11-25, [#118](https://github.com/viko-nexus/organon/pull/118)). Installed after
      the Milestone A trial.
- [x] **Cache guard implementation:** native Claude chats can compact or continue locally before
      cache expiry (2026-12-02, [#184](https://github.com/viko-nexus/organon/pull/184)).
- [x] **Moved** (2026-12-12): cache guard live verification: both actions and the real idle warning window remain open
      ([phase 14 verification](phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02)).
- [x] ~~**Output trimming** built into the Rust host, only for commands that step 1 shows produce
      large output.~~ **Dropped** 2026-12-29 ([D-127](../product/decisions.md)): the data does not
      justify it.

## 3. Guide the agents

Rules for the role prompts (version 2, [phase-08-role-prompts-v2.md](phase-08-role-prompts-v2.md)):

- one phase of work per chat (develop, test, deploy);
- wide searches go to a sub-agent, so their output stays out of the main context;
- read the relevant part of a file, not the whole file;
- run independent reads together in one step, so a task takes fewer steps.

- [x] Added to every role's draft as "Saving tokens" (2026-11-25).
- [x] **Moved** (2026-12-12): verify that these instructions appear in migrated role chats in
  [phase 20 step 6a](phase-20-rust-agent-runtime.md#how). Current activation was not verified.

Track installed cache-guard acceptance once under [phase 14](phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02).
Output trimming remains a separate, measurement-driven change.

## Targets

On comparable long tasks, per project, before and after:

- context per step well below today's ~490K;
- fewer steps per prompt than today's ~94.

They are checked on the Usage pages once step 1 is installed.

Baseline, 7 days to 2026-11-25, from step 1 run read-only on this Mac:

| Workspace | Context per step | Steps per prompt | Cache writes, share of priced cost |
|---|---|---|---|
| organon | 430K | 26 | 17% |
| app-inventaset | 390K | 43 | 19% |
| akun-pajak | 395K | 20 | 24% |
| My KPI | 428K | 18 | 34% |

### Re-measure 2026-12-29

7 days to 2026-12-29, read-only from the installed host's `usage.history` (`days: 7`), no code
change. Context per step is `contextTokens / steps`; steps per prompt is `promptSteps / prompts`.
Of the four baseline workspaces only organon had use in this window.

| Workspace | Context per step | Steps per prompt | Cache writes, share of priced cost |
|---|---|---|---|
| organon, all sessions | 224K | 218 | 27% |
| organon, owner-typed sessions only | 226K | 24 | n/a |

- **Context per step fell from 430K to about 225K**, below the ~490K target line, in both views.
- **Steps per prompt is not comparable as it is counted today.** 15,473 of organon's 17,408 steps
  came from 11 sub-agent sessions, which have no typed prompts, so the all-sessions figure divides
  their steps by the owner's 80 prompts. Counting only sessions with typed prompts gives 24
  against the baseline's 26. The baseline did not split sub-agents out, so its share of them is not
  known.
- **Cache-write share rose from 17% to 27%.** Not explained yet; a likely cause is the sub-agents,
  each of which writes its own context to the cache from the start (not verified).
- All workspaces: 7,235M tokens, 97.7% of them read from cache (baseline 98.7%).
- **The Usage page now splits sub-agents out of steps per prompt** ([#644](https://github.com/viko-nexus/organon/pull/644)):
  Claude sub-agent sessions (`agent-` session ids) count in a new `subagentSteps`, shown as
  "Sub-agents: N steps (X%)" under steps per prompt; context per step stays over all steps.
- Installed 2026-12-29 as install-644: the installed host's usage.history (days 7, served by Rust)
  gives organon 17,540 steps, 15,582 of them sub-agent steps (89%), and 24 steps per prompt.
