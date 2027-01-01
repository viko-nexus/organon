# Roadmap

Organon is for our own use. Each phase must leave a working app. A later phase starts only after the
owner has used the earlier one and still wants the next. A merged or installed build is not the
same as live acceptance. Moved work is tracked in its destination phase.

## Phases in order

Every plan in this folder is a numbered phase, in the order it was or will be developed. Since
install-688 (2026-12-31, phase 13) the Rust host in `app-rs/` runs alone: host-service is retired
(D-130) and every chat runs in Rust (D-128).

Every phase file was checked against the code and the merged PRs on 2026-12-31
([#693](https://github.com/viko-nexus/organon/pull/693), [#694](https://github.com/viko-nexus/organon/pull/694)). `[x]` closes an item in this roadmap: shipped, moved,
superseded, or archived, as indicated. It does not certify live acceptance for a moved or archived
item. `[ ]` remains open, including deferred work and live checks not run yet. See
[D-100](../product/decisions.md#d-100--2026-12-12--one-active-home-for-each-roadmap-item).
Phases are done as one package (D-129).

### Active

- [ ] 30 · [The `organon` CLI in Rust](phase-30-rust-cli.md) — approved 2027-01-02 (D-135): 11 fixed steps; cloud-only commands and self-update dropped, CLI ships only with the app.
- [ ] 31 · [Codex through `codex app-server`](phase-31-rust-codex.md) — planned (D-132), after the
      Codex quota returns on 2027-01-21.

### Built, live checks open

These phases are built and installed. What stays open are checks with real accounts or devices
that were not run; each phase file names them as "not verified".

- [ ] 03 · [Remote access](phase-03-remote-access.md) (built 2026-11-18, [#8](https://github.com/viko-nexus/organon/pull/8)): a Screen
      Sharing session from a second device.
- [ ] 14 · [Owner review findings, 2026-12-01](phase-14-owner-review-2026-12-01.md): all findings
      are fixed and provider resume is done (phase 20); the cache guard is still to be seen live.
- [ ] 15 · [Self-learning memory, after Hermes Agent](phase-15-self-learning-memory.md): automatic
      stage 1, the quota pre-check and the in-chat revision ([#305](https://github.com/viko-nexus/organon/pull/305), [#306](https://github.com/viko-nexus/organon/pull/306)) are
      installed; review and injection run in the Rust host. Fresh-chat recall with real Claude, Codex
      and Antigravity remains.
- [ ] 17 · [Chat provider dropdown and active provider identity](phase-17-chat-provider-dropdown.md)
      ([#228](https://github.com/viko-nexus/organon/pull/228), [#306](https://github.com/viko-nexus/organon/pull/306); the dropdown is in `chat-ui` since phase 23): a move to a
      Claude model on 9Router and a rejected move remain.
- [ ] 19 · [Agents and provider fallback the OpenBot way](phase-19-openbot-agents-and-fallback.md):
      the agent store, Providers and Agents pages, backup models ([#274](https://github.com/viko-nexus/organon/pull/274)), the skill store
      ([#376](https://github.com/viko-nexus/organon/pull/376)), skills dialog ([#378](https://github.com/viko-nexus/organon/pull/378)), versions ([#380](https://github.com/viko-nexus/organon/pull/380)), learned skills
      ([#381](https://github.com/viko-nexus/organon/pull/381)) and account pools ([#383](https://github.com/viko-nexus/organon/pull/383)) are installed. Open: a skill used by Claude,
      Codex and Antigravity in the installed app, and a pool move between two real accounts.
- [ ] 20 · [The agent runtime moves to the Rust host](phase-20-rust-agent-runtime.md) (D-95,
      D-128): every chat runs in Rust; Node's chat runtime was deleted in 7-r7 ([#673](https://github.com/viko-nexus/organon/pull/673),
      install-674) and the hand-off code in 7-r8 ([#677](https://github.com/viko-nexus/organon/pull/677)–[#679](https://github.com/viko-nexus/organon/pull/679), install-680). Pi
      and Gemini CLI run only in a terminal (D-107). Open: 9 live checks, among them the real Codex
      move and way back (Codex quota until 2027-01-21), an OpenCode chat (`opencode` is not on this
      Mac's `PATH`), CLI `sessions create` and `resume`, an import from history, the changes card and
      Undo, a memory review, and the sidebar status and notifications.

### Deferred or blocked

- [ ] 05 · [Servers monitor](phase-05-servers-monitor.md) (MVP, containers and alerts built
      2026-11-21 to 11-22, in Electron main; step 3, security checks and actions, not started).
- [ ] 11 · [Selling Organon](phase-11-commercial-release.md) (deferred proposal; no go decision).
- [ ] 21 · [Team chat: an orchestrator agent hands work to other agents](phase-21-team-chat.md)
      (approved 2026-12-12, D-97). Not started: phase 20, which it waited for, is done; it waits for
      the owner's three answers. A revised plan is in [#309](https://github.com/viko-nexus/organon/pull/309), not merged.

### Completed, archived, or superseded

- [x] 00 · Repository and this roadmap (done 2026-11-17).
- [x] 01 · [Rename and disconnect](phase-01-rename-and-disconnect.md) (done 2026-11-18, [#1](https://github.com/viko-nexus/organon/pull/1)).
- [x] 02 · [Local automations](phase-02-local-automations.md) — Done 2026-11-18 in [#4](https://github.com/viko-nexus/organon/pull/4). Local schedules in Electron main; not replaced by Team Chat.
- [x] 04 · [Role agents](phase-04-role-agents.md) — Archived 2026-12-12. Terminal roles shipped in [#9](https://github.com/viko-nexus/organon/pull/9). November trial closed without a verdict; migrated to agents in [20.6a](phase-20-rust-agent-runtime.md#how). The pipeline and board remain separate ideas.
- [x] 06 · [QA findings 2026-11-22](phase-06-qa-findings-2026-11-22.md) (fixed in
      [#74](https://github.com/viko-nexus/organon/pull/74)–[#81](https://github.com/viko-nexus/organon/pull/81); F-14 fixed 2026-11-26).
- [x] 07 · [Resource guard](phase-07-resource-guard.md) (built 2026-11-22, [#77](https://github.com/viko-nexus/organon/pull/77), D-47); whether it still pauses chat agents' tools under the Rust host is not verified, a phase 13 follow-up).
- [x] 08 · [Role prompts, version 2](phase-08-role-prompts-v2.md) — Archived 2026-12-12. Defaults shipped in [#167](https://github.com/viko-nexus/organon/pull/167); no blanket reset. Validate effective instructions in [20.6a](phase-20-rust-agent-runtime.md#how).
- [x] 09 · [Token methodology](phase-09-token-methodology.md) — Done 2026-12-29: targets re-measured ([#643](https://github.com/viko-nexus/organon/pull/643)), the Usage page splits sub-agent steps out of steps per prompt ([#644](https://github.com/viko-nexus/organon/pull/644), install-644), output trimming dropped (D-127). Live cache-guard acceptance is tracked in [14](phase-14-owner-review-2026-12-01.md#item-7-local-handoff-and-cache-guard-2026-12-02).
- [x] 10 · [OpenBot ideas](phase-10-openbot-ideas.md) — Archived 2026-12-12. Adopted work is tracked in [15](phase-15-self-learning-memory.md), [19](phase-19-openbot-agents-and-fallback.md), and [21](phase-21-team-chat.md); other rows remain ideas, not deliverables.
- [x] 12 · [Plain folders with files and chat](phase-12-plain-folder-workspaces.md) (done
      2026-11-26, [#144](https://github.com/viko-nexus/organon/pull/144)–[#148](https://github.com/viko-nexus/organon/pull/148); design in [D-77](../product/decisions.md)).
- [x] 13 · [Rust host: finish the port and retire the Node host-service](phase-13-rust-host-cleanup.md) —
      Done 2026-12-31 (D-78, D-130): waves 3 to 6 moved every host call to Rust, and the retirement
      package R0 to R6 ([#682](https://github.com/viko-nexus/organon/pull/682)–[#688](https://github.com/viko-nexus/organon/pull/688), E2E fixes [#690](https://github.com/viko-nexus/organon/pull/690)) retired host-service
      in one install. Dev-app E2E: run 1 passed 10 of 12, run 2 passed checks 9 and 12. Installed and
      verified as install-688 (no host-service process or file; rollback install-680). `organon
      start` runs the Rust host. Follow-ups are listed for the next phase.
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
- [x] 27 · [Repo cleanup: remove dead code and stale docs](phase-27-repo-cleanup.md) —
      Approved 2026-12-31: upstream docs and plans, host-service down to a types package, the hidden cloud-only settings, and the third-party plugins. Done 2026-12-31: [#698](https://github.com/viko-nexus/organon/pull/698), [#697](https://github.com/viko-nexus/organon/pull/697), [#699](https://github.com/viko-nexus/organon/pull/699), [#700](https://github.com/viko-nexus/organon/pull/700); dev-app E2E 8 of 9 pass (the Organon Anywhere button never renders, predates the phase, follow-up). Installed and verified as install-700 (merge `57d5f79f0a`): signature, bundle hash, local API and chats PASS; `/next/stats` 117 Rust calls, 0 fallback.
- [x] 28 · [The pty daemon in Rust](phase-28-rust-pty-daemon.md) — done 2027-01-01
      ([#704](https://github.com/viko-nexus/organon/pull/704)-[#708](https://github.com/viko-nexus/organon/pull/708), D-133): the host starts a Rust pty daemon from its own
      binary; no Node daemon. Dev-app E2E 10/10 PASS; installed as install-708.
- [x] 29 · [Electron main logic in the Rust host](phase-29-rust-main-logic.md) — done 2027-01-01
      ([#711](https://github.com/viko-nexus/organon/pull/711)-[#716](https://github.com/viko-nexus/organon/pull/716), D-134): viewer-github, system detection, attachments and
      automations served by the host; automation data moved from `local.db` to `host.db`. Dev-app
      E2E PASS (real PR data unverified). Installed and verified as install-716 (merge `78dd2b486e`):
      `/next/stats` 140 Rust calls, 0 fallback; the owner's 4 automations and 56 runs moved.

## Phase 0 · Repository (done 2026-11-17)

- [x] Private repo [viko-nexus/organon](https://github.com/viko-nexus/organon), GitHub Actions
      disabled before the first push. The repository is public since 2026-12-24 (D-113).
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
