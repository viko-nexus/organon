# Token methodology: measure, slim, guide

Agreed 2026-11-25. Organon saves tokens with its own features, measured on its own data, instead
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

**Status:** in progress (step 1).

## 2. Slim the context

- **Token hint and "Continue in a new chat":** done in
  [#118](https://github.com/viko-nexus/organon/pull/118), installed after the Milestone A trial.
- **Cache guard:** a large chat left idle near cache expiry is offered a compact or a new chat
  before the cache expires (an idea from OpenBot). This comes after step 1 shows how much cache
  writes cost.
- **Output trimming** built into the Rust host, only for commands that step 1 shows produce large
  output. Low priority by today's data.

## 3. Guide the agents

Rules for the role prompts (version 2, [role-prompts.md](role-prompts.md)):

- one phase of work per chat (develop, test, deploy);
- wide searches go to a sub-agent, so their output stays out of the main context;
- read the relevant part of a file, not the whole file;
- run independent reads together in one step, so a task takes fewer steps.

## Targets

On comparable long tasks, per project, before and after:

- context per step well below today's ~490K;
- fewer steps per prompt than today's ~94.

They are checked on the Usage pages once step 1 is installed.
