# OpenBot ideas for Organon

Started 2026-11-24. The owner and Claude go through features seen in OpenBot
([nightly-labs/openbot at 5464e57](https://github.com/nightly-labs/openbot/tree/5464e5743b411ab076ad36225adcd72d2e61d4fd)),
one at a time, against Organon's current state. Performance comes first: an idea that keeps a
process or a connection running all the time needs a reason that outweighs its cost.

**Current disposition:** historical ideas catalogue, not a second implementation queue.
Providers, Agents, avatars and job titles are tracked in [phase 19](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order);
self-learning memory in [phase 15](phase-15-self-learning-memory.md); delegation in
[phase 21](phase-21-team-chat.md). [D-92](../product/decisions.md#d-92--2026-12-12--openbot-code-and-prompts-may-be-copied-settings-follow-openbot)
replaces D-61’s ideas-only rule for personal use, subject to OpenBot’s license and `NOTICE`.
The order below is the historical proposal, not the active roadmap.

## Ground rules

- OpenBot is licensed under PolyForm Noncommercial 1.0.0
  ([LICENSE](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/LICENSE)).
  Follow D-92 for personal use; do not assume the license covers anticipated commercial use.
- OpenBot's blob avatars come from `@norbert_bodziony/bloub` 0.7.0 (MIT), which describes itself as
  "SVG recreation of the x.ai bot avatar". We do not use it; Organon gets its own look.

## Items

| # | Item | Status |
|---|---|---|
| 1 | Status pill at the top centre of the screen | Agreed 2026-11-24 |
| 2 | Release notes after an update | Agreed 2026-11-24 |
| 3 | Mobile app | Postponed 2026-11-24 |
| 4 | Servers that keep agents running when the desktop is off | Agreed 2026-11-24, after Organon Next |
| 5 | Style, interface size, fonts, Computer Use | Agreed 2026-11-24 |
| 6 | Providers, response personality, memory and storage per agent, remote desktop | Agreed 2026-11-24 |
| 7 | Workflows and layout | Agreed 2026-11-24 |
| 8 | Marketplace apps | Agreed 2026-11-24 |
| 9 | Agent identity and design | Agreed 2026-11-24 |
| 10 | Skill add-ons | Agreed 2026-11-24 |
| 11 | Agents as chat bots | Agreed 2026-11-24 |

Decisions: [D-61](../product/decisions.md) (the review as a whole) and
[D-62](../product/decisions.md) (chat bots, which changes D-36 for bots only). The order of work is
at the end of this file.

## Performance rule for every item

- Measure idle memory and CPU before and after each item with the resource journal
  (`~/.organon/resources.jsonl`). An item that raises idle memory is not merged without the owner's
  yes.
- Nothing runs while it is not on screen or in use: no new always-on window, timer or connection,
  except the chat-bot connections the owner turns on (item 11).

## 1. Status pill at the top centre of the screen

**OpenBot:** a "Dynamic Island" under the notch. One transparent window per display stays open all
the time, also when there is no news
([dynamic-island-window.ts L337-L397](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/main/dynamic-island-window.ts#L337-L397)).

**Organon today:** it already knows when an agent stops, asks for permission or fails, and shows a
macOS notification with a sound
([notificationContent.ts L31-L34](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/apps/desktop/src/renderer/routes/_authenticated/components/V2NotificationController/lib/notificationContent.ts#L31-L34)).
The tray icon shows only the host-service status
([tray/index.ts L313-L342](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/apps/desktop/src/main/lib/tray/index.ts#L313-L342)).

**Agreed (2026-11-24):**
- The pill appears only when there is news: an agent is done, needs permission, or failed. It hides
  after a few seconds or when clicked. A click opens that agent's workspace in Organon.
- One pill, on the laptop's own screen, in the top layer, centred under the notch.
- The Organon logo shows in the pill whenever the pill is on screen. When there is no news, the
  pill and the logo are gone (the owner chose this over a logo that stays on screen, which would
  keep one extra process running).
- No OpenBot agent names such as "PR Shepherd": the pill uses Organon's own names.
- The pill says which project the news comes from: the project's icon and name, then the workspace
  or agent, then the status.

**Performance:** no extra process while there is no news.

## 2. Release notes after an update

**OpenBot:** notes are written per release and bundled in the app. They show once after an update,
grouped as New, Improved and Fixed, and nothing is downloaded
([whats-new-releases.json](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/renderer/src/features/updates/whats-new-releases.json)).

**Organon today:**
- The release-notes dialog inherited from upstream fetches its content from a web address that does
  not exist, so it never shows.
- The version stays 2.0.9 on every install
  ([package.json](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/apps/desktop/package.json)),
  so the macOS About panel always shows 2.0.9 and the app cannot tell an update from its version.
- The repo has no release tags; the only tag is `upstream-cloud-reference`.
- The UI is translated into 18 languages with Lingui, English and Indonesian among them.

**Agreed (2026-11-24):**
- Each install of a new build raises the version, and the release gets a git tag and a GitHub
  release on `origin` with the same notes. Nothing goes to the `upstream` remote.
- The version shows in the app and in About Organon.
- The notes come from the pull requests merged since the previous release: short sentences, each
  linked to its pull request, grouped as New and Fixed.
- The notes are translated like the rest of the UI and follow the app's language; a line with no
  translation falls back to English.
- They are bundled in the app and show once, the first time Organon opens after an update.
- Until the first release the version is 0.0.0. The first release waits for the decision on the
  Milestone A trial (2026-11-24 to 2026-11-26) or for the Organon Next results. Before the version
  changes, check what reads it (version checks between desktop, host-service and CLI); the change
  ships with the next install, not as a restart during the trial.

**Performance:** none at run time; a small bundled file, shown once.

## 3. Mobile app

**OpenBot:**
- An iPhone and Android app for chats with agents, voice, viewing the computer's screen and
  notifications.
- Phones connect through OpenBot's own services for sign-in, connection relay, notifications and
  app updates
  ([apps/mobile/README.md L161-L167](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/apps/mobile/README.md#L161-L167)).
  Self-hosting means running copies of all of them
  ([self-hosting.md L1-L33](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/self-hosting.md#L1-L33)).
- To accept phones, the desktop keeps a hidden window and an open connection running all the time.

**Organon today:** the mobile app was removed in the hard fork (D-14). The roadmap sends phone use to
Claude Code Remote Control and does not plan an iPhone app of our own
([phase-00-roadmap.md L55-L77](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/docs/plan/roadmap.md#L55-L77)).
Phase 3 gives Screen Sharing over Tailscale.

**Agreed (2026-11-24): postponed.**
- Now: Claude Code Remote Control to continue agent sessions from the phone, and Screen Sharing over
  Tailscale to see the Mac.
- Later, after item 4: the Organon host serves a simple web page that the phone's browser opens over
  Tailscale. No app store and no third-party cloud.

**Performance:** OpenBot's way adds a constant load on the Mac. Ours adds almost none, because the
host already runs.

## 4. Servers that keep agents running when the desktop is off

**OpenBot:**
- A server is the whole OpenBot app running without a screen on Linux (a VPS or Docker), installed
  with one script
  ([self-hosted-server.md L12-L60](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/self-hosted-server.md#L12-L60)).
- The desktop reaches it through OpenBot's own relay services.
- There is no data sync. Each server keeps its own agents and data; the desktop is a remote control
  for many servers, and an agent moves by an export file
  ([servers.md L297-L330](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/architecture/servers.md#L297-L330)).

**Organon today:**
- The host stops when Organon quits (D-18).
- The "hosts" feature inherited from upstream depends on upstream's cloud and is off.
- The Rust host already runs as the front door, at about 12–14 MB against 107–188 MB for
  host-service (docs/app-rs/milestone-a.md). Waves 3–6 are still to port.
  (Closed 2026-12-31: every wave is ported and host-service is retired; the Rust host runs alone,
  [phase 13](phase-13-rust-host-cleanup.md), D-130.)

**Agreed (2026-11-24):**
1. Finish the Rust host first (waves 3–6). It is the server program: small and needs no screen.
2. Install the Rust host on a VPS.
3. Organon on the Mac lists several hosts, "This Mac" and the servers. Agents on a server keep
   running when the Mac is off.
4. As in OpenBot, data is not synced: the desktop views and controls each host. Code moves through
   git.
5. **No extra tools for the user.** The connection needs no Tailscale and no relay or second VPS.
   We may follow OpenBot's flow or design our own, as long as it stays secure and light.

**Proposed connection (to confirm when the work starts):**
- A server has a public address, so the Mac connects to it directly; no relay is needed.
- Installing the server prints a one-time pairing code. The owner types it into Organon once. The
  code carries what Organon needs to recognise that server later, so a stranger cannot pose as it.
- After pairing, the connection is encrypted and needs the server's key. The server opens only the
  one port Organon uses.
- A relay (OpenBot's way) is only needed when neither side has a public address, for example two
  Macs behind home routers. That case is out of scope for now.

**Performance:** on the Mac, one connection, only while a server is open in Organon. On the server,
the Rust host is small; the agents themselves (Claude Code) use most of the memory, not measured
yet.

## 5. Style, interface size, fonts, Computer Use

**OpenBot:** blob avatars from another author's package that calls itself a recreation of the x.ai
bot avatar; an interface-size setting from 67% to 200%; one font for the whole app, chosen from the
fonts installed on the computer; and `cua-driver` (MIT) bundled in the app for Computer Use
([native-runtime.lock.json L242-L250](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/native-runtime.lock.json#L242-L250)).

**Organon today:** roles have no icon or colour, and only custom agents have an icon. Zoom works with
Cmd +/- from 0.25× to 5× but has no setting
([window.ts L93-L107](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/apps/desktop/src/lib/trpc/routers/window.ts#L93-L107)).
Fonts can be set for the editor and the terminal only. The Computer Use skill asks the user to
install the driver
([computer/SKILL.md](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/plugins/organon/skills/computer/SKILL.md)).

**Agreed (2026-11-24):**
- Our own simple, friendly avatar set, one colour per agent (designed under item 9).
- An "Interface size" slider in Settings that uses the existing zoom.
- A font choice for the whole app. The list of installed fonts is read only while Settings is open.
- Bundle `cua-driver` so the user installs nothing. It runs only while an agent uses it and stops
  by itself afterwards.

**Performance:** the slider, the font and the avatars cost nothing. Computer Use costs only while it
is in use. The bundled driver makes the app larger; by how much is not measured yet.

## 6. Providers, response personality, memory and storage per agent, remote desktop

**OpenBot:**
- Many agents, plus custom OpenAI-compatible endpoints and detection of local model servers
  (Ollama, LM Studio).
- One response personality for the whole server, "natural" or "classic"; only the prompt changes
  ([servers.md L1236-L1242](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/architecture/servers.md#L1236-L1242)).
- A background memory review that calls the model every 10, 20 or 40 turns.
- Disk usage per server, agent and conversation, with a bounded, cached scan.
- Remote desktop through a separate streaming program (Sunshine), started per session
  ([computer-use.md L171-L272](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/architecture/computer-use.md#L171-L272)).

**Organon today:**
- Seven chat agents: Claude, Codex, Gemini, OpenCode, Pi, agy and pdev
  ([acpCatalogue.ts L32-L105](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/packages/host-service/src/chat-v3/acpCatalogue.ts#L32-L105)).
- A persona per role, for Claude only (D-21).
- Memory per role through Claude Code's own memory: off, local, project or user.
- No storage view.
- Remote desktop through macOS Screen Sharing (phase 3), which needs no install.

**Agreed (2026-11-24):**
- Detect installed agents and local models, only while Settings is open. Custom endpoints only when
  there is a need.
- A "Brief / Detailed" personality choice per agent, for every agent, not only Claude.
- Memory: a setting to choose manual or automatic. Manual is a "Save to memory" action. Automatic
  summarises at an interval the owner sets and is off by default, because it calls the model in the
  background and uses tokens.
- A Storage page per project, workspace and agent, with a clean-up action for old items. Sizes are
  measured only while the page is open.
- Keep macOS Screen Sharing. Later it may run through the server of item 4 so that no Tailscale is
  needed; this idea is to be tested.

**Performance:** nothing above runs while idle, except automatic memory when the owner turns it on.

**Note added 2026-11-24: a free agent.** OpenBot offers a free agent: OpenCode with its free
models, which need no account and no sign-in. OpenBot downloads and pins the OpenCode CLI, lists the
free models first and labels them "Free"
([README L200-L206](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/README.md#L200-L206),
[providers.md L752-L770](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/architecture/providers.md#L752-L770)).
- Organon already runs OpenCode as a chat agent, from version 1.15.5, but the user installs it
  ([acpCatalogue.ts L68-L75](https://github.com/viko-nexus/organon/blob/d02cd3c62/app/packages/host-service/src/chat-v3/acpCatalogue.ts#L68-L75)).
  Whether its free models already work in Organon is not tested.
- OpenCode's free models are free "for a limited time", and their data terms differ per model:
  some providers keep no data and do not train on it, while for others the team "is using this time
  to collect feedback and improve the model"
  ([OpenCode Zen](https://opencode.ai/docs/zen/)).
- **Proposed:** Organon offers OpenCode with its free models so that a new user can start without
  any AI account: it installs OpenCode when asked, lists free models first with a "Free" label, and
  shows each free model's data terms before its first use. Organon itself records nothing (D-63);
  the notice is about the model's provider.
- **Performance:** OpenCode runs only during a chat session, like the other agents.

## 7. Workflows and layout

**OpenBot:**
- A Workflows page: a canvas where steps are joined into a graph — agents, approvals, conditions,
  triggers (schedule or webhook) and outputs. Each run is recorded and earlier versions of a
  workflow can be restored
  ([glossary.md L75-L82](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/glossary.md#L75-L82)).
- Sidebar order: Pinned, "Needs you" (with Answer, Review and Take over), Unread, then the agents,
  with Unread and Working filters
  ([SidebarNav.tsx L75-L79](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/packages/ui/src/features/sidebar/SidebarNav.tsx#L75-L79)).
- An agent dock: a second window, always on screen, for quick chats
  ([agent-dock-window.ts L30](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/main/agent-dock-window.ts#L30)).

**Organon today:** Automations with schedule triggers only
([scheduler.ts](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/apps/desktop/src/main/lib/automations/scheduler.ts)).
Hand-offs between agents and an approval gate are planned in phase 4 step 2 and not built
([phase-04-role-agents.md](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/docs/plan/phase-4-role-agents.md)).

**Agreed (2026-11-24):**
- **The visual workflow canvas is what the owner needs.** It is the goal, not an optional later
  step. The first version may offer a few step types (agent, approval, trigger, output) and grow
  from there; it builds on Automations, adds a webhook trigger, and completes phase 4 step 2.
- Add a "Needs you" group and a Working filter to the sidebar. The group lists the same news as
  the pill from item 1, so news missed on the pill can still be found there.
- No agent dock: it would keep a window running all the time.

**Performance:** the canvas and the sidebar work only while they are open. A workflow costs only
while it runs, and then about what its agents cost.

## 8. Marketplace apps

**OpenBot:** an app is a connector to an outside service (an MCP server) plus optional skills,
signed in with the service's own account or a key. The catalog is 256 hand-written entries served
from OpenBot's server, refreshed at most every 6 hours and only when the page is open
([integrations.md L370-L420](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/architecture/integrations.md#L370-L420)).
It uses no outside marketplace.

**Organon today:** the plugin pages inherited from upstream are hidden, and their list is empty
because it depends on upstream's server. Claude Code has its own plugin marketplaces, already in use
on this laptop ([plugin-marketplaces](https://code.claude.com/docs/en/plugin-marketplaces)).

**Agreed (2026-11-24):**
- No catalog or server of our own. Two official sources:
  1. Claude Code's plugin marketplaces, for bundles of skills, agents and apps.
  2. The official MCP Registry, a public list of MCP servers
     ([registry API](https://registry.modelcontextprotocol.io/v0/servers?limit=2)). Claude Code
     handles sign-in for remote MCP servers itself ([mcp](https://code.claude.com/docs/en/mcp)).
- **Each provider has its own plugin support.** The marketplace must show what works with which
  agent. Proposed view, to design when the work starts:
  - One Marketplace page with tabs by kind: Apps (MCP), Skills, Agents.
  - Each card shows the agents it works with (Claude, Codex, Gemini, ...) and greys out the others.
  - Install asks "for which agents" and writes each agent's own configuration.
  - A filter by agent shows only what that agent can use.
  - Which agents support MCP servers and skills, and where each keeps them, is to be checked per
    agent before building; nothing is assumed.
- Prefer remote (online) apps. A local app adds one process on the Mac for each agent session.

**Performance:** the list loads only while the Marketplace page is open, then is cached. An
installed app runs only while an agent uses it.

## 9. Agent identity and design

**OpenBot:** 28 ready-made agents, each with a name, a title that names one job and its result, an
avatar, a colour and a set of skills. Its house style: one job, an approval gate, and evidence for
each claim
([production-catalog/README.md](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/marketplace/production-catalog/README.md)).
The agents show as cards: "Your agents", "Featured" and categories.

**Organon today:** five roles (Product, Analyst, Developer, Tester, Deployer); a role can run on
several providers. A role has only a name: no avatar, colour or job title
([roles.ts L20-L27](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/packages/host-service/src/trpc/router/settings/roles.ts#L20-L27)).
Role names do not show in the sidebar yet.

**Agreed (2026-11-24):**
- Our own avatars: simple, friendly shapes with a face, made from the agent's name, one colour per
  agent, replaceable.
- A short job title per agent, such as "Tester: pass or fail, with evidence".
- The avatar shows everywhere: sidebar, chat, the pill (item 1), the workflow canvas (item 7) and
  the marketplace (item 8).
- An agent gallery with "Your agents" and "Templates"; our five roles are the first templates.

**Agent prompts (decided 2026-11-24).** The owner first wanted OpenBot's 28 agent prompts, because
Organon has no solid prompts yet. Those prompts are part of OpenBot and fall under PolyForm
Noncommercial, and Organon is used for business work, so copying them without a commercial licence
is a licence risk. Of three options (write our own on the same structure; buy a commercial licence,
then copy; start from permissively licensed collections), the owner chose the first:
- Claude writes our own prompts on the same structure: one job, a named result, its inputs, an
  approval gate, and evidence for each claim.
- A structure is an idea, not text: we do not paraphrase OpenBot's prompts one by one.

**Performance:** avatars are small static images. Any animation runs only on hover; nothing loops.

## 10. Skill add-ons

**OpenBot:** skills are installed per agent, and a card shows "on N of 10" agents. A skill can be
imported from a GitHub link, pinned to one commit, and must have a `SKILL.md`
([github-skill-source.ts L31-L202](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/src/main/github-skill-source.ts#L31-L202)).
"Create skill" opens no editor: it asks an agent to write the skill. Each install sends a receipt to
OpenBot's server.

**Organon today:** skill on/off switches exist, but their page is hidden behind the plugins flag
([disabled-skills.ts L39](https://github.com/viko-nexus/organon/blob/2394b86fff8502cfc5ca90c79846c5ba41e6acfb/app/packages/agent-setup/src/disabled-skills.ts#L39)).
The role editor (Claude only) has a skill list per role. There is no import.

**Agreed (2026-11-24):**
- Skills become a tab of the Marketplace (item 8), showing "on N agents" with a switch per agent.
- Import from a GitHub link, pinned to one commit, with the content shown before it is installed:
  a skill is instructions an agent follows, so a hostile skill could tell an agent to leak data.
- "Create skill" asks an agent to write it, as in OpenBot.
- Nothing is reported to any server.

**Performance:** none. Skills are files on disk, read while the page is open.

## 11. Agents as chat bots

**OpenBot:**
- WhatsApp through a fork of Baileys, an unofficial WhatsApp Web client, inside the app and with no
  cloud. A number links by QR code or pairing code. The owner chooses which contacts and groups may
  give work; an Orchestrator agent answers short messages itself and hands other work to the right
  agent
  ([messaging.md L9-L209](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/messaging.md#L9-L209)).
- Telegram, Slack and Discord go through OpenBot's cloud, which holds the bot tokens; they cannot be
  self-hosted
  ([self-hosting.md L18-L19](https://github.com/nightly-labs/openbot/blob/5464e5743b411ab076ad36225adcd72d2e61d4fd/docs/self-hosting.md#L18-L19)).

**Hermes Agent** (Nous Research, MIT) also links WhatsApp through a Baileys bridge, and its docs
warn of a ban risk and advise a dedicated number, no bulk messages, and no messages to people who
have not written first
([whatsapp.md](https://github.com/NousResearch/hermes-agent/blob/20fe5a9bba5cb1cfc9d493e69441596c18eddb86/website/docs/user-guide/messaging/whatsapp.md)).

**Organon today:** Messages shows WhatsApp, Telegram and Google Chat as web pages, "without an AI in
between" (D-36). There is no bot. One WhatsApp page used about 250–420 MB in the resource journal on
2026-11-23 and 2026-11-24.

**Facts weighed:**
- WhatsApp's terms forbid reverse engineering its services and unauthorised access, also through
  automated means ([terms](https://www.whatsapp.com/legal/terms-of-service)), so an unofficial
  client puts the linked number at risk of a ban. How likely a ban is, we do not know.
- The official WhatsApp Cloud API needs a Meta Business account, number verification and a public
  webhook ([Cloud API](https://developers.facebook.com/docs/whatsapp/cloud-api)). The owner finds
  that too complex.
- Baileys is MIT ([npm](https://www.npmjs.com/package/baileys)); it depends on `libsignal`, which is
  GPL-3.0. Organon is never distributed (AGENTS.md), so the GPL's conditions on distribution do not
  come into play; this is a reading of the licence, not legal advice.

**Agreed (2026-11-24):**
1. **Telegram bot first.** The official Bot API ([docs](https://core.telegram.org/bots/api)); the
   bot is made in the Telegram app through @BotFather, so the user installs nothing. Only accounts
   the owner allows can give work. The Orchestrator uses our own prompt (item 9).
2. **WhatsApp through an unofficial client, as Hermes and OpenBot do**, not the official API.
   Guards:
   - Before a number is linked, the app explains the ban risk in the app's language, and the owner
     confirms once.
   - The app advises a dedicated number for the bot.
   - The bot never writes first, sends no bulk messages, and answers only contacts and groups the
     owner allows.
   - When WhatsApp changes its protocol the link may break until the library is updated; the app
     says so instead of failing silently.
   - The WhatsApp client runs in a small process of its own, started only while a number is linked;
     later it can run on a server (item 4).
3. Messages stays as it is; the bots are separate.

**Performance:** the Telegram bot keeps one small connection waiting for messages. A linked
WhatsApp number keeps one connection open, far lighter than a WhatsApp web page; its memory is to be
measured.

## Order of work

Organon Next (waves 3–6) continues alongside; performance work keeps priority. New host-side logic
(storage scan, workflow runs, bot connections) is weighed for the Rust host first, so that it is not
written twice; the WhatsApp client is the exception, as its library is JavaScript.

Related work done since the review: per-project usage and costs in rupiah
([#117](https://github.com/viko-nexus/organon/pull/117)), the new-chat hint
([#118](https://github.com/viko-nexus/organon/pull/118)) and the token measures
([#120](https://github.com/viko-nexus/organon/pull/120)), all in [phase 9](phase-09-token-methodology.md).
The checklist below was closed as a queue on 2026-12-12. **Archived** does not mean built;
**Moved** identifies the phase that now tracks that work.

**Stage A — light, mostly screen work** (after the Milestone A trial ends):
- [x] 1. **Archived:** Status pill (item 1) and the "Needs you" sidebar group (item 7).
- [x] 2. **Shipped:** agent avatars and titles in [#272](https://github.com/viko-nexus/organon/pull/272).
- [x] 3. **Archived:** Interface size slider and app font (item 5).
- [x] 4. **Moved:** per-agent skills work is tracked in [phase 19 steps 9–10](phase-19-openbot-agents-and-fallback.md#steps-one-pr-each-in-order). This does not mark the GitHub import shipped.
- [x] 5. **Archived:** Release notes and version display (item 2); the first release waits for the trial decision.
      About shows 0.0.0 since 2026-11-27 ([#167](https://github.com/viko-nexus/organon/pull/167), D-79).

**Stage B — bigger features:**
- [x] 1. **Archived:** Workflow canvas, first version (item 7) — the owner's main need.
- [x] 2. **Archived:** Telegram bot, then the WhatsApp bot with its risk notice (item 11).
- [x] 3. **Archived:** Marketplace per provider (item 8).
- [x] 4. **Partly moved:** self-learning memory is tracked in [phase 15](phase-15-self-learning-memory.md). Personality and the Storage page remain archived ideas.
- [x] 5. **Archived:** Bundled Computer Use (item 5).
- [x] 6. **Archived:** Our own agent prompts for the templates (item 9).

**Stage C — after Organon Next:**
- [x] 1. **Archived:** Servers that keep agents running (item 4).
- [x] 2. **Archived:** A mobile web page served by the host (item 3).
