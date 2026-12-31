# Roadmap

Organon is for our own use. Each phase must leave a working app. A later phase starts only after the
owner has used the earlier one and still wants the next. A merged or installed build is not the
same as live acceptance. Moved work is tracked in its destination phase.

## Phases in order

Every plan in this folder is a numbered phase, in the order it was or will be developed. Organon
now runs in place behind the front door ([Rust host docs](../app-rs/README.md); Milestone A trial
2026-11-24 to 2026-11-26: [passed](../app-rs/milestone-a.md#verdict-passed-2026-11-26)).

Review dated 2026-12-12; every open phase checked again on 2026-12-17. `[x]` closes an item in this roadmap: shipped, moved, superseded, or archived,
as indicated. It does not certify implementation or live acceptance for a moved or archived item.
`[ ]` remains open, including deferred work. See [D-100](../product/decisions.md#d-100--2026-12-12--one-active-home-for-each-roadmap-item).

### Active

- [x] 13 · [Rust host: finish the port and retire the Node host-service](phase-13-rust-host-cleanup.md)
      **Done 2026-12-31:** retirement as one package, steps R0 to R6 and one install, no trial
      ([retirement package](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30), D-130).
      R0 to R5 are merged ([#683](https://github.com/viko-nexus/organon/pull/683) to [#687](https://github.com/viko-nexus/organon/pull/687));
      R6 (migrations move, CLI dist ships the Rust host, host-service leaves every build) is merged ([#688](https://github.com/viko-nexus/organon/pull/688)).
      E2E run 1 (2026-12-31): 10 of 12 checks pass; check 9 (the migration alert closes by itself)
      and check 12 (`organon start` hangs on health.check; the dist's `bin/organon` is a self-symlink)
      fail. Fixed in [#690](https://github.com/viko-nexus/organon/pull/690); run 2 passes both (2026-12-31).
      Installed and verified 2026-12-31 16:40 as install-688 (no host-service process or file; rollback install-680).
      Follow-ups go to the next phase ([list](phase-13-rust-host-cleanup.md#retirement-package-d-129-survey-2026-12-30)).
      (waves 3, 5 and 6 shipped: the PR runtime, terminals, panes, agent runs and resume,
      workspace create, restore and delete, the event bus, file watching and `usage` run in Rust,
      the last installed 2026-12-24 ([#474](https://github.com/viko-nexus/organon/pull/474)).
      Step 6-5 (the last host calls on Node, [#507](https://github.com/viko-nexus/organon/pull/507)–[#513](https://github.com/viko-nexus/organon/pull/513))
      installed 2026-12-25 as install-512: only `sessions.closedMidTurn` and probes still reach Node.
      6-5h, 7-1 and 7-2 ([#515](https://github.com/viko-nexus/organon/pull/515)–[#519](https://github.com/viko-nexus/organon/pull/519))
      installed 2026-12-25 as install-519. 7-3 to 7-6 and 7-15 (direct chat create, cap eviction,
      side-by-side starts, browser, auth quarantine; [#520](https://github.com/viko-nexus/organon/pull/520)–[#529](https://github.com/viko-nexus/organon/pull/529), switch [#526](https://github.com/viko-nexus/organon/pull/526))
      installed 2026-12-25 as install-526. Switch 3 (7-7a, 7-7c, 7-11a, 7-11b, 7-12, 7-13,
      7-13b, 7-14; [#554](https://github.com/viko-nexus/organon/pull/554)) installed 2026-12-25 as
      install-554. The UI create fix F1 ([#571](https://github.com/viko-nexus/organon/pull/571)) installed as install-574 and the plain-folder PR page O2 ([#575](https://github.com/viko-nexus/organon/pull/575)) as install-583. Naming in Rust (7-10c, 7-10d, switch 7-10e), the session account (7-11c) and the auth respawn (7-16) ([#606](https://github.com/viko-nexus/organon/pull/606), [#608](https://github.com/viko-nexus/organon/pull/608), [#609](https://github.com/viko-nexus/organon/pull/609)) installed and verified 2026-12-26 as install-609, with phase 23's 5c ([#605](https://github.com/viko-nexus/organon/pull/605)). 7-7b closed by survey ([#613](https://github.com/viko-nexus/organon/pull/613)). The start backfills (7-8b-1) and the undecided auth file (7-8b-2) run in Rust ([#611](https://github.com/viko-nexus/organon/pull/611), [#612](https://github.com/viko-nexus/organon/pull/612), switch [#614](https://github.com/viko-nexus/organon/pull/614)), installed and verified 2026-12-26 as install-614 with the host manifest (7-8c-1, [#615](https://github.com/viko-nexus/organon/pull/615)) still off. The host-only parts (7-8c-0 [#620](https://github.com/viko-nexus/organon/pull/620) [#621](https://github.com/viko-nexus/organon/pull/621), 7-8c-2 [#617](https://github.com/viko-nexus/organon/pull/617), 7-8c-3 [#618](https://github.com/viko-nexus/organon/pull/618), 7-8c-4 [#619](https://github.com/viko-nexus/organon/pull/619)) are built and off; with them `workspace:create-settled` is told by Rust. Installed and verified 2026-12-26 as install-619 (`/next/stats` 144 Rust, 1 original). 7-8c-5: the chat pane no longer resends a failed create ([#623](https://github.com/viko-nexus/organon/pull/623)), a failed chat launch is shown instead of dropped ([#624](https://github.com/viko-nexus/organon/pull/624)), and the Rust host makes `chat.db` at start so the first chat on a fresh data folder works (old bug O3, [#626](https://github.com/viko-nexus/organon/pull/626)); installed and verified 2026-12-26 as install-624 (`/next/stats` 122 Rust, 1 original). Open follow-ups: Stop does not cut a failed chat's 3 automatic recoveries; a workspace create stays on "Creating workspace" when the host dies mid-create. The host-only file stays E2E-only until phase 20 moves Antigravity.
      `/fwd`, page watchers and Pages were removed (D-114). The drizzle folder moved to `app-rs` in R6. Legacy
      Channels/Devs and Tasks were removed in [#250](https://github.com/viko-nexus/organon/pull/250)
      and [#251](https://github.com/viko-nexus/organon/pull/251). Milestone B and Node retirement
      follow phase 20).
- [ ] 19 · [Agents and provider fallback the OpenBot way](phase-19-openbot-agents-and-fallback.md)
      (agent store and Providers/Agents settings shipped, including
      [backup models](https://github.com/viko-nexus/organon/pull/274); runtime fallback and role
      migration were done in phase 20. [Chat profile binding](phase-19-openbot-agents-and-fallback.md#c-skills)
      is the groundwork for skills. The skill store is built ([#376](https://github.com/viko-nexus/organon/pull/376), installed 2026-12-17), and Claude finds an agent's skills; the
      skills dialog is installed ([#378](https://github.com/viko-nexus/organon/pull/378)). Skills can be created and
      keep every version ([#380](https://github.com/viko-nexus/organon/pull/380)). Agents can learn skills from
      their chats ([#381](https://github.com/viko-nexus/organon/pull/381)). Chats can share a provider's
      accounts ([#383](https://github.com/viko-nexus/organon/pull/383)). What remained came with phase 20: Antigravity and Codex on the switch, both on since 2026-12-30).
- [ ] 20 · [The agent runtime moves to the Rust host](phase-20-rust-agent-runtime.md)
      (D-95). State on 2026-12-24; details and evidence are in the phase file.
      - Done: steps 1 and 2. Step 3 for Antigravity and OpenCode ([#317](https://github.com/viko-nexus/organon/pull/317) to
        [#335](https://github.com/viko-nexus/organon/pull/335)), installed with its switch off ([#336](https://github.com/viko-nexus/organon/pull/336)).
      - In the host, mostly done: step 6, resume, attachments and retention ([#337](https://github.com/viko-nexus/organon/pull/337));
        step 4, Claude and Codex through their translators ([#338](https://github.com/viko-nexus/organon/pull/338)).
      - Usage limits and failed turns, the first part of step 5 ([#339](https://github.com/viko-nexus/organon/pull/339)).
      - Rust chats have status, notifications and account in the sidebar ([#340](https://github.com/viko-nexus/organon/pull/340)).
      - Rust chats add to the owner's memory, and Antigravity's spent quota is shown as a limit ([#341](https://github.com/viko-nexus/organon/pull/341)).
      - Rust chats have form questions, steering and turn checkpoints ([#342](https://github.com/viko-nexus/organon/pull/342)),
        rewind and fork ([#343](https://github.com/viko-nexus/organon/pull/343)), sub-agents and
        background tasks ([#344](https://github.com/viko-nexus/organon/pull/344)).
      - Claude passed its check through the desktop UI in a test app, with five bugs fixed ([#347](https://github.com/viko-nexus/organon/pull/347)),
        and is on in the installed app since 2026-12-16 13:10 WITA.
      - The host moves a Rust chat to its next provider at a limit or a provider error, and back
        after the reset (step 5, [#350](https://github.com/viko-nexus/organon/pull/350)).
        Seen live on 2026-12-17: real limits moved two chats, one over three Claude logins, to 9Router.
        A move to the real Codex and the way back are still to be seen.
      - Agents' instructions and rules apply in their chats, and the five roles are agents (step 6a, [#351](https://github.com/viko-nexus/organon/pull/351)).
      - Messages from the rest of the app reach Rust chats, chats a restart cut off can go on, and
        unwatched agents stop (first part of step 7, [#352](https://github.com/viko-nexus/organon/pull/352)).
      - OpenCode is on the switch since 2026-12-17 ([D-106](../product/decisions.md#d-106--2026-12-17--opencode-goes-on-the-rust-switch)); its CLI is not installed on this Mac.
      - Claude chats on 9Router and other gateways run in Rust; `9router` is on the switch since 2026-12-16 19:59 WITA ([#353](https://github.com/viko-nexus/organon/pull/353)).
        Installed with #352 on 2026-12-16 19:45 WITA; signature, hashes, local API and chat list checked, the UI not.
      - A stopped Claude chat Node made goes on in Rust when it is opened ([#356](https://github.com/viko-nexus/organon/pull/356), D-105); installed 2026-12-16 21:17 WITA and seen live with the owner's own 9Router chat.
      - Chats the CLI and automations start run in Rust too ([#357](https://github.com/viko-nexus/organon/pull/357)); installed 2026-12-16 22:46 WITA, to be checked live.
      - A conversation Claude had outside Organon opens in Rust with its history ([#358](https://github.com/viko-nexus/organon/pull/358)), and the history picker lists them from Rust ([#359](https://github.com/viko-nexus/organon/pull/359)); installed 22:46, the lists checked, a real import not yet.
      - Rust answers the CLI's host calls too ([#360](https://github.com/viko-nexus/organon/pull/360)) and reads chats for it ([#361](https://github.com/viko-nexus/organon/pull/361)); installed 22:46 and compared with Node on 193 chats.
      - Snapshots, the changes card and Undo of Rust chats run in Rust ([#363](https://github.com/viko-nexus/organon/pull/363)), with the same result as Node's; installed 23:50.
      - The Rust host reviews its own chats for the owner's memory ([#365](https://github.com/viko-nexus/organon/pull/365)); installed 2026-12-17 00:40, to be seen live.
      - The Rust host decides the sidebar status and notifications of its chats ([#366](https://github.com/viko-nexus/organon/pull/366)); installed 2026-12-17 01:19, to be seen live.
      - The CLI's `sessions resume` runs in Rust ([#367](https://github.com/viko-nexus/organon/pull/367)); installed 2026-12-17, to be seen live.
      - The chat API's types are in the chat package, so the UI no longer needs `chat-runtime` ([#368](https://github.com/viko-nexus/organon/pull/368)).
      - Codex passed its live check on 2026-12-24 (a reply, approval, Stop, steer and resume after a
        restart) and is on the switch since install-503, 2026-12-25 ([D-117](../product/decisions.md#d-117--2026-12-24--codex-goes-on-the-rust-switch)).
      - Antigravity passed its live check on 2026-12-30 (a reply, approval and refusal, Stop and
        resume after a restart) and goes on the switch with install-646 ([D-116](../product/decisions.md#d-116--2026-12-30--antigravity-goes-on-the-rust-switch)).
      - Step 7's retirement plan (D-128): 7-r1 to 7-r3 done 2026-12-30 ([#650](https://github.com/viko-nexus/organon/pull/650), [#654](https://github.com/viko-nexus/organon/pull/654), [#655](https://github.com/viko-nexus/organon/pull/655), the last off);
        7-r4 built off ([#660](https://github.com/viko-nexus/organon/pull/660)); 7-r5 switched on ([#663](https://github.com/viko-nexus/organon/pull/663), host log watch open); 7-r6 moves done (#665-#668); 7-r7 Node chat runtime deleted and Node chatless on (#671-#673); 7-r8 Node hand-off code and chat flags gone, `rust-chat-on` not read (#677-#679); step 5's way back past a limited backup fixed ([#656](https://github.com/viko-nexus/organon/pull/656)); the real Codex answer waits for its quota (2027-01-21).
      - Open, in order: the rest of the live checks of steps 5 and 7; the rest of step 7
        ([what still needs `chat-v3`](phase-20-rust-agent-runtime.md#what-still-needs-chat-v3)).
      - Pi and Gemini CLI no longer run as chats ([#372](https://github.com/viko-nexus/organon/pull/372), [D-107](../product/decisions.md#d-107--2026-12-17--pi-and-gemini-cli-no-longer-run-as-chats)); installed 2026-12-17.
      - New Claude, OpenCode, Codex and Antigravity chats run in Rust.

### Awaiting verification

- [ ] 03 · [Remote access](phase-03-remote-access.md) (built 2026-11-18, [#8](https://github.com/viko-nexus/organon/pull/8); a session
      from a second device still to be tested).
- [ ] 14 · [Owner review findings, 2026-12-01](phase-14-owner-review-2026-12-01.md) — all findings are fixed; only the cache guard is still to be seen live. Provider resume is tracked in [20](phase-20-rust-agent-runtime.md#how).
- [ ] 15 · [Self-learning memory, after Hermes Agent](phase-15-self-learning-memory.md)
      (automatic stage 1 and quota pre-check installed; approval and fresh-chat recall E2E remain).
- [ ] 17 · [Chat provider dropdown and active provider identity](phase-17-chat-provider-dropdown.md)
      (manual switching, picker, title, shortcuts, and narrow layout verified on [#306](https://github.com/viko-nexus/organon/pull/306); real-limit fallback seen live 2026-12-17; a move to a Claude model on 9Router and a rejected move remain).

### Approved, not started

None.

### Deferred or blocked

- [ ] 05 · [Servers monitor](phase-05-servers-monitor.md) (MVP, containers and alerts built
      2026-11-21 to 11-22; security checks not started).
- [x] 09 · [Token methodology](phase-09-token-methodology.md) — Done 2026-12-29: targets re-measured ([#643](https://github.com/viko-nexus/organon/pull/643)), the Usage page splits sub-agent steps out of steps per prompt ([#644](https://github.com/viko-nexus/organon/pull/644), install-644), output trimming dropped (D-127). Live cache-guard acceptance is tracked in [14](phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02).
- [ ] 11 · [Selling Organon](phase-11-commercial-release.md) (deferred proposal; no go decision).
- [ ] 21 · [Team chat: an orchestrator agent hands work to other agents](phase-21-team-chat.md)
      (approved 2026-12-12, D-97; Agents page shipped, and the runtime runs Claude,
      9Router and OpenCode chats in Rust. Not started: it waits for the end of phase 20 and the owner's answers; a
      revised plan is in [#309](https://github.com/viko-nexus/organon/pull/309), not merged).

### Completed, archived, or superseded

- [x] 00 · Repository and this roadmap (done 2026-11-17).
- [x] 01 · [Rename and disconnect](phase-01-rename-and-disconnect.md) (done 2026-11-18, [#1](https://github.com/viko-nexus/organon/pull/1)).
- [x] 02 · [Local automations](phase-02-local-automations.md) — Done 2026-11-18 in [#4](https://github.com/viko-nexus/organon/pull/4). Local schedules in Electron main; not replaced by Team Chat.
- [x] 04 · [Role agents](phase-04-role-agents.md) — Archived 2026-12-12. Terminal roles shipped in [#9](https://github.com/viko-nexus/organon/pull/9). November trial closed without a verdict; migrated to agents in [20.6a](phase-20-rust-agent-runtime.md#how). The pipeline and board remain separate ideas.
- [x] 06 · [QA findings 2026-11-22](phase-06-qa-findings-2026-11-22.md) (fixed in
      [#74](https://github.com/viko-nexus/organon/pull/74)–[#81](https://github.com/viko-nexus/organon/pull/81); F-14 fixed 2026-11-26).
- [x] 07 · [Resource guard](phase-07-resource-guard.md) (built 2026-11-22, [#77](https://github.com/viko-nexus/organon/pull/77), D-47).
- [x] 08 · [Role prompts, version 2](phase-08-role-prompts-v2.md) — Archived 2026-12-12. Defaults shipped in [#167](https://github.com/viko-nexus/organon/pull/167); no blanket reset. Validate effective instructions in [20.6a](phase-20-rust-agent-runtime.md#how).
- [x] 10 · [OpenBot ideas](phase-10-openbot-ideas.md) — Archived 2026-12-12. Adopted work is tracked in [15](phase-15-self-learning-memory.md), [19](phase-19-openbot-agents-and-fallback.md), and [21](phase-21-team-chat.md); other rows remain ideas, not deliverables.
- [x] 12 · [Plain folders with files and chat](phase-12-plain-folder-workspaces.md) (done
      2026-11-26, [#144](https://github.com/viko-nexus/organon/pull/144)–[#148](https://github.com/viko-nexus/organon/pull/148); design in [D-77](../product/decisions.md)).
- [x] 16 · [One provider list](phase-16-one-provider-list.md) — Superseded 2026-12-12. [#224](https://github.com/viko-nexus/organon/pull/224) is history; surviving UI checks are in [17](phase-17-chat-provider-dropdown.md#acceptance), per-agent fallback in [20.5](phase-20-rust-agent-runtime.md#how).
- [x] 18 · [One persistent Files view per local workspace](phase-18-single-files-view.md) —
      Acceptance complete 2026-12-13 on [#304](https://github.com/viko-nexus/organon/pull/304);
      installed resize, pending Save, and two-Files CLI close passed.
- [x] 22 · [Sidebar pages open as a resizable layer over the workspace](phase-22-overlay-pages-layout.md) —
      Done 2026-12-24 ([#486](https://github.com/viko-nexus/organon/pull/486)–[#499](https://github.com/viko-nexus/organon/pull/499), D-115):
      the six sidebar pages open as a layer by default, or full page per page; new projects go to
      the selected sidebar folder; Settings → Projects follows the sidebar.
      Owner fixes in #498/#499 (drawer layout, Messages, re-opened projects); installed and verified 2026-12-24 as install-499.
      Step 9 ([#503](https://github.com/viko-nexus/organon/pull/503)): chat pane keys under the drawer, sidebar toggle in the drawer; installed 2026-12-25 as install-503; the owner accepted phase 22 in the installed app that day.
- [x] 23 · [One shared chat module](phase-23-shared-chat-module.md) —
      Approved 2026-12-25 (D-120): one composer, model picker and provider list on every screen, styled like the VS Code extension's chat. Done 2026-12-26: [#585](https://github.com/viko-nexus/organon/pull/585)–[#603](https://github.com/viko-nexus/organon/pull/603) installed and verified as install-603 (merge `bd7a9200e1`): the VS Code look on every chat (D-122), the shared composer in the terminal, comment boxes and Design mode, the Brain picker, compact transcripts, and live model picks. 5c removed the old terminal input ([#605](https://github.com/viko-nexus/organon/pull/605)). Follow-ups: the desktop `Composer` move into `chat-ui`, Storybook, Ultracode.
- [x] 24 · [Browser tabs over CDP](phase-24-browser-cdp-tabs.md) —
      Approved 2026-12-26 (D-125): a pane's CDP endpoint shows the tabs opened from it, `context.newPage()` opens a new pane, named tabs reuse their pane, so agents' Playwright tests stay in Organon's browser. 24-1 to 24-3 done 2026-12-26 ([#629](https://github.com/viko-nexus/organon/pull/629), dev-app E2E with real Playwright passed checks 1 to 11). 24-4: the switch turns it on by default (`next-browser-tabs-off` turns it off), with the incognito close fix F6 ([#630](https://github.com/viko-nexus/organon/pull/630)). Done 2026-12-26: installed and verified as install-630. Follow-up F7 (incognito tab lost on a workspace switch) fixed in phase 26.
- [x] 25 · [New Workspace uses the chat panel's provider list](phase-25-new-workspace-provider-list.md) —
      Approved 2026-12-27 (D-126): the New Workspace picker shows the chat panel's rows (providers, logins, 9Router upstreams, custom providers); terminal-only agents leave it. 25-1 to 25-3 done 2026-12-27 ([#633](https://github.com/viko-nexus/organon/pull/633), behind a flag; the dev-app E2E passed on its second run after the F1 fix). 25-4: the switch turns it on by default, with the G1/G2 fix: a created chat opens on its config ([#634](https://github.com/viko-nexus/organon/pull/634)). Done 2026-12-27: installed and verified as install-634.
- [x] 26 · [Follow-up bugs from phases 13, 24 and 25](phase-26-follow-up-bugs.md) —
      Approved 2026-12-27: the launch prompt on a fresh restart, Stop and automatic recoveries, a create stuck when the host dies, the lost incognito tab (F7), a test seam for the Keychain tool, and 5 failing browser-bridge tests. Done 2026-12-27: 26-1 [#640](https://github.com/viko-nexus/organon/pull/640), 26-4 [#641](https://github.com/viko-nexus/organon/pull/641), 26-5a [#638](https://github.com/viko-nexus/organon/pull/638), 26-5b [#639](https://github.com/viko-nexus/organon/pull/639); 26-2 and 26-3 not reproduced and closed with E2E evidence. Installed and verified as install-641.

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

Done: [local scheduled automations](phase-02-local-automations.md) run in Electron main.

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

The [terminal-role rollout](phase-04-role-agents.md) is archived. The five roles and the Deployer
approval gate became agents in [phase 20 step 6a](phase-20-rust-agent-runtime.md#how) on 2026-12-16. The original review
pipeline, workspace role picker, and board are separate ideas, not [Team Chat](phase-21-team-chat.md) scope.

## Not planned

- A separate Rust rebuild app. Organon moves to Rust in place under [D-78](../product/decisions.md)
  and [D-95](../product/decisions.md); UI and shell stay React and Electron.
- Our own iPhone app.
- Upstream cloud workspaces, pages, channels, billing, and leaderboard. Local Team Chat is phase 21.
- Selling or publishing Organon. If that ever changes, rename first (decision D-05). A plan for it,
  not decided, is [phase 11](phase-11-commercial-release.md).
