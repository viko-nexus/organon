# Roadmap

Organon is for our own use. Each phase must leave a working app. A later phase starts only after the
owner has used the earlier one and still wants the next.

## Phases in order

Every plan in this folder is a numbered phase, in the order it was or will be developed. Organon
Next, the Rust rebuild, runs alongside in [docs/app-rs/](../app-rs/README.md) (Milestone A trial
2026-11-24 to 2026-11-26: [passed](../app-rs/milestone-a.md#verdict-passed-2026-11-26)).

- [x] 00 · Repository and this roadmap (done 2026-11-17).
- [x] 01 · [Rename and disconnect](phase-01-rename-and-disconnect.md) (done 2026-11-18, [#1](https://github.com/viko-nexus/organon/pull/1)).
- [x] 02 · [Local automations](phase-02-local-automations.md) (done 2026-11-18, [#4](https://github.com/viko-nexus/organon/pull/4)).
- [ ] 03 · [Remote access](phase-03-remote-access.md) (built 2026-11-18, [#8](https://github.com/viko-nexus/organon/pull/8); a session
      from a second device still to be tested).
- [ ] 04 · [Role agents](phase-04-role-agents.md) (steps 1–3 done, [#9](https://github.com/viko-nexus/organon/pull/9); trial and step 2
      still open).
- [ ] 05 · [Servers monitor](phase-05-servers-monitor.md) (MVP, containers and alerts built
      2026-11-21 to 11-22; security checks not started).
- [x] 06 · [QA findings 2026-11-22](phase-06-qa-findings-2026-11-22.md) (fixed in
      [#74](https://github.com/viko-nexus/organon/pull/74)–[#81](https://github.com/viko-nexus/organon/pull/81); F-14 fixed 2026-11-26).
- [x] 07 · [Resource guard](phase-07-resource-guard.md) (built 2026-11-22, [#77](https://github.com/viko-nexus/organon/pull/77), D-47).
- [ ] 08 · [Role prompts, version 2](phase-08-role-prompts-v2.md) (approved 2026-11-27, D-79; each
      installed role still to be reset to default).
- [ ] 09 · [Token methodology](phase-09-token-methodology.md) (measuring and the new-chat hint
      merged; installed after the trial).
- [ ] 10 · [OpenBot ideas](phase-10-openbot-ideas.md) (agreed 2026-11-24; stages A, B and C not
      started).
- [ ] 11 · [Selling Organon](phase-11-commercial-release.md) (proposed, not decided).
- [x] 12 · [Plain folders with files and chat](phase-12-plain-folder-workspaces.md) (done
      2026-11-26, [#144](https://github.com/viko-nexus/organon/pull/144)–[#148](https://github.com/viko-nexus/organon/pull/148); design in [D-77](../product/decisions.md)).
- [ ] 13 · [Rust host: finish the port and retire the Node host-service](phase-13-rust-host-cleanup.md)
      (approved 2026-11-26, D-78; wave 3 done, #151–#161 and #169; wave 4 stopped after 4-2,
      [#173](https://github.com/viko-nexus/organon/pull/173); wave 5 in progress, 5-1
      [#176](https://github.com/viko-nexus/organon/pull/176) and 5-2 [#178](https://github.com/viko-nexus/organon/pull/178)).
- [ ] 14 · [Owner review findings, 2026-12-01](phase-14-owner-review-2026-12-01.md) (items 1–5,
      UI fixes, in one build; items 6–10 next: provider switch, local handoff, sleeping webviews
      and agents).
- [ ] 15 · [Self-learning memory, after Hermes Agent](phase-15-self-learning-memory.md) (approved
      2026-12-03, D-86: stage 1 first, cheaper review model by quota, global + per-project memory).
- [ ] 16 · [One provider list: chat default, picker, rings and fallback](phase-16-one-provider-list.md)
      (approved 2026-12-04, D-88).
- [ ] 17 · [Chat provider dropdown and active provider identity](phase-17-chat-provider-dropdown.md)
      (installed 2026-12-04, [#228](https://github.com/viko-nexus/organon/pull/228); full installed UI verification pending).
- [ ] 18 · [One persistent Files view per local workspace](phase-18-single-files-view.md)
      (installed 2026-12-04, [#229](https://github.com/viko-nexus/organon/pull/229);
      core owner-assisted installed checks passed; independent review blocked by OAuth,
      exact narrow-breakpoint verification remains open).
- [ ] 19 · [Agents and provider fallback the OpenBot way](phase-19-openbot-agents-and-fallback.md)
      (approved 2026-12-12, D-91 to D-94; steps 1 and the agent table done, #258, #261; step 7
      done for now, #265, #266, #268, #269, #270; steps 2 to 6 wait for phase 20).
- [ ] 20 · [The agent runtime moves to the Rust host](phase-20-rust-agent-runtime.md)
      (D-95; step 1 spike done 2026-12-12, D-99; step 2 installed and verified 2026-12-12,
      [#277](https://github.com/viko-nexus/organon/pull/277); step 3 starts with Antigravity).
- [ ] 21 · [Team chat: an orchestrator agent hands work to other agents](phase-21-team-chat.md)
      (approved 2026-12-12, D-97; after phase 19 step 8 and phase 20; not started).

## Phase 0 · Repository (done 2026-11-17)

- [x] Private repo [viko-nexus/organon](https://github.com/viko-nexus/organon), GitHub Actions
      disabled before the first push.
- [x] Upstream `main` copied with full history (head `0f39bae`), code moved into `app/`.
- [x] `AGENTS.md`, `CLAUDE.md`, docs with the plan, decisions, naming and research.

## Phase 1 · Rename and disconnect (done 2026-11-18)

Organon builds with its own name and identity, runs beside the official upstream app, and makes no
request to any upstream server. Core works: add a local project, create a workspace,
run Claude Code in it, review the diff.

Task list: [phase-01-rename-and-disconnect.md](phase-01-rename-and-disconnect.md).

## Project folders (done 2026-11-18)

Group projects in the sidebar by the folder that holds their repository, so `~/Projects/doa-sas/*`
shows under `doa-sas` (decision D-16). Folders collapse, a project can be moved by hand, and the
grouping is kept in local SQLite.

Opening a folder that holds repositories, such as `~/Projects/doa-sas`, offers to import each one
as a project instead of running `git init` on the folder (decision D-17, done 2026-11-18).

## Phase 2 · Local automations

Scheduled agent runs without their cloud. Task list:
[phase-02-local-automations.md](phase-02-local-automations.md). **Done 2026-11-18** on
`feat/local-automations`, [#4](https://github.com/viko-nexus/organon/pull/4) (decision D-18): schedule triggers only, run by the app's
main process; event triggers stay out.

- Schedules stored in local SQLite, parsed with the existing rrule code
  ([packages/shared/src/rrule.ts](https://github.com/paradevai/paradev/blob/0f39bae78889d2d3f23510190b01d7fe67a979b9/packages/shared/src/rrule.ts)).
- A scheduler in the app (main process or host service) creates a workspace and starts the agent
  when a run is due. Runs and their results are kept in SQLite.
- The laptop must be on. A run missed while it slept is shown, not silently dropped.
- GitHub or Slack triggers need a public address; at first they are skipped or replaced by polling
  with `gh`.

## Phase 3 · Remote access

Use the laptop's Organon from another computer without their relay (decision D-19). Task list:
[phase-03-remote-access.md](phase-03-remote-access.md).

- macOS Screen Sharing over a private network: Cloudflare Mesh by default, Tailscale as the other
  choice, picked in Organon's settings. Nothing is opened to the Internet.
- Organon's settings show whether this Mac is reachable and can keep it awake while plugged in.
- Later, only if Screen Sharing is not enough: a desktop Organon on another machine connects to the
  laptop's host service directly, through Cloudflare Tunnel locked with Cloudflare Access.
- Phone: not through Organon (the official iPhone app is tied to their servers). Use Claude Code
  Remote Control instead.

## Phase 4 · Role agents

Agents with their own role, tools and skills: developer, tester, deployer, analyst, product.

1. Without code changes first: role files started as `claude --agent <role>` with per-role
   permission rules, registered as custom agents in Settings → Agents (decision D-20). All five
   roles are tried on real work for a week; the Deployer stops for the owner's yes and runs a
   security check before merge. Task list: [phase-04-role-agents.md](phase-04-role-agents.md).
2. Then, only if step 1 proves useful:
   - Handoff pipeline: developer finishes, tester starts on the same branch, then deployer; state
     stored in SQLite so it survives restarts.
   - Roles as a first-class choice when creating a workspace, with a role label in the sidebar.
   - Approval gate: the deployer stops and waits for the owner's yes before any merge or deploy.
   - A board showing who works on what and what is stuck.

## Not planned

- Migrating Organon to Rust in place (D-06). A separate Rust + TypeScript rebuild beside it is
  allowed (D-55, D-56); its docs are in [app-rs/](../app-rs/README.md).
- Our own iPhone app.
- Cloud workspaces, pages, channels, billing, leaderboard.
- Selling or publishing Organon. If that ever changes, rename first (decision D-05). A plan for it,
  not decided, is [phase 11](phase-11-commercial-release.md).
