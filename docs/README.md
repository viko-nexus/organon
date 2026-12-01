# Organon docs

| Doc | What it holds |
|---|---|
| [plan/phase-00-roadmap.md](plan/phase-00-roadmap.md) | Every phase in development order, with its status; what each early phase delivers and what is not planned. |
| [plan/phase-01-rename-and-disconnect.md](plan/phase-01-rename-and-disconnect.md) | Phase 1, done 2026-11-18: rename, disconnect, local sign-in and API. |
| [plan/phase-02-local-automations.md](plan/phase-02-local-automations.md) | Phase 2, done 2026-11-18: scheduled agent runs stored and run on this laptop (D-18). |
| [plan/phase-03-remote-access.md](plan/phase-03-remote-access.md) | Phase 3, built 2026-11-18 in [#8](https://github.com/viko-nexus/organon/pull/8): Screen Sharing over Cloudflare Mesh or Tailscale (D-19). |
| [plan/phase-04-role-agents.md](plan/phase-04-role-agents.md) | Phase 4, set up 2026-11-18 in [#9](https://github.com/viko-nexus/organon/pull/9): five Claude Code role agents with per-role permission rules (D-20), in a one-week trial. |
| [plan/phase-05-servers-monitor.md](plan/phase-05-servers-monitor.md) | Built 2026-11-21 to 11-22: agentless VPS and container monitoring over this Mac's SSH (MVP, containers, alerts); security checks not started. |
| [plan/phase-06-qa-findings-2026-11-22.md](plan/phase-06-qa-findings-2026-11-22.md) | Findings from testing every feature after the cleanup, with a proposed fix for each. |
| [plan/phase-07-resource-guard.md](plan/phase-07-resource-guard.md) | Built 2026-11-22 in [#77](https://github.com/viko-nexus/organon/pull/77): watches memory pressure, puts Messages to sleep, holds automations and pauses heavy agent processes (D-47). |
| [plan/phase-08-role-prompts-v2.md](plan/phase-08-role-prompts-v2.md) | Draft 2026-11-24, for the owner's review: version 2 of the five role prompts, on one structure (job and result, inputs, steps, approval gates, result, done when, when stuck). |
| [plan/phase-09-token-methodology.md](plan/phase-09-token-methodology.md) | Agreed 2026-11-25: save tokens with Organon's own features (measure, slim the context, guide the agents), measured on the usage data (D-64). |
| [plan/phase-10-openbot-ideas.md](plan/phase-10-openbot-ideas.md) | Agreed 2026-11-24: which OpenBot features Organon takes as ideas, with its own code, and in what order (D-61, D-62). |
| [plan/phase-11-commercial-release.md](plan/phase-11-commercial-release.md) | Proposed 2026-11-24, not started: selling Organon to developers worldwide, payments through a Merchant of Record, and what must be done first (D-63). |
| [plan/phase-14-owner-review-2026-12-01.md](plan/phase-14-owner-review-2026-12-01.md) | The owner's review of 2026-12-01: eleven items, UI fixes 1–5 first, with the worktree audit and E2E results. |
| [product/decisions.md](product/decisions.md) | Decision log with date, reason and evidence. |
| [product/naming.md](product/naming.md) | Why "Organon", the names we checked, and the risk that comes with it. |
| [brand/README.md](brand/README.md) | The lyre logo: SVG sources, macOS icon, stamp, colours and rules. |
| [app-rs/README.md](app-rs/README.md) | Organon Next, the Rust + TypeScript rebuild beside Organon (D-55 to D-58): analysis, browser engine, name and ids, the first spike, and the plan for moving host-service to Rust. |
| [research/right-panel-spike.md](research/right-panel-spike.md) | Whether Servers, Mail and Messages can get a right-side Session panel; deferred, with what it would take. |
| [tech/build.md](tech/build.md) | How to build Organon.app and install it in /Applications. |
| [tech/dev-run.md](tech/dev-run.md) | How to run Organon in development: no database, Docker or account. |
| [tech/upstream-sync.md](tech/upstream-sync.md) | Retired (D-14 hard fork). How upstream was merged before. |

Code references point at upstream commit
[`0f39bae`](https://github.com/paradevai/paradev/commit/0f39bae78889d2d3f23510190b01d7fe67a979b9),
the commit Organon was copied from. In this repo the same file lives under `app/`, for example
upstream `apps/desktop/src/main/env.main.ts` is `app/apps/desktop/src/main/env.main.ts` here.
