# Phase 22 · Sidebar pages open as a resizable layer over the workspace

**Status: done 2026-12-25. Approved 2026-12-24 by the owner ([D-115](../product/decisions.md#d-115--2026-12-24--sidebar-pages-open-as-a-layer-by-default), answers below). Steps 0 to 9 in [#486](https://github.com/viko-nexus/organon/pull/486) to [#503](https://github.com/viko-nexus/organon/pull/503), installed as install-503; the owner accepted the phase on 2026-12-25 ([Install](#install-2026-12-24)).**

## Request

The owner showed a screenshot on 2026-12-24 (not stored in the repo: it shows client projects and
accounts). In it, a page opened from the sidebar covers the workspace area as a layer between the
left sidebar and the right chat pane, and the chat pane stays visible and usable.

The owner asked:

- **Which pages:** Pull requests, Messages, Workspaces, Mail, Servers and Usage open as such a
  layer.
- **Resizable:** the layer can be dragged wider.
- **Full page:** the layer can also be switched to a full page.
- **Setting:** a setting chooses whether these pages open as a layer or as a full page.

## How it works today (main `a33f88075c`)

- These pages are routes under the dashboard: `pull-requests`, `messages`, `mail`, `servers`,
  `v2-workspaces`
  ([routes/_authenticated/_dashboard](https://github.com/viko-nexus/organon/tree/a33f88075c/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard)).
  Usage lives under settings
  ([settings/usage](https://github.com/viko-nexus/organon/tree/a33f88075c/app/apps/desktop/src/renderer/routes/_authenticated/settings/usage)).
- The dashboard layout renders the selected route in one `<Outlet />`. That route replaces the
  workspace while it is shown
  ([layout.tsx L140-L152](https://github.com/viko-nexus/organon/blob/a33f88075c/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/layout.tsx#L140-L152)).
- Mail and Messages already keep a `LaptopPanel` mounted beside every page, so their shells live on
  while another page is shown. The layer can reuse that idea.

## Target layout

```
┌──────────┬───────────────────────────────┬──────────────┐
│ sidebar  │ layer: Pull requests / Mail … │ chat pane    │
│          │ (workspace stays mounted      │ (stays       │
│ Messages◀│  underneath)                  │  visible)    │
│          │                          ⇔ drag edge         │
└──────────┴───────────────────────────────┴──────────────┘
  layer header: [title] ……………… [⤢ full page] [✕ close]
```

- **Layer mode (the default):** the page opens over the workspace area, from the sidebar's
  edge up to the chat pane. The workspace stays mounted under it, so terminals and the browser keep
  running. Esc, ✕ or clicking the same sidebar item again closes the layer.
- **Resize:** the right edge drags. The width is remembered per page, with a minimum width and a
  maximum that stops at the chat pane.
- **Full page:** the ⤢ button turns the layer into a full page that also covers the chat pane,
  and back again.
- **Setting:** Settings → Appearance (or Layout) gets "Open as: Layer / Full page" for each of the
  six pages, each one defaulting to Layer.

## Steps (one PR each, in order)

0. [x] **Prep (owner request, 2026-12-24):** drop "Open in right pane" from the center "+" menu
   ([#487](https://github.com/viko-nexus/organon/pull/487)) and the pull request list from the right pane's New Tab ([#488](https://github.com/viko-nexus/organon/pull/488)).
1. [x] **Layer shell:** a layer container in the dashboard layout that renders the six routes over
   the workspace instead of replacing it. Opening and closing work, and the workspace stays
   mounted. Behind a setting that is off. Done 2026-12-24, [#486](https://github.com/viko-nexus/organon/pull/486).
   - [x] 1b. Usage moves from `/settings/usage/*` to `/usage/*`, with redirects from the old paths,
     so it can open as a layer. Done 2026-12-24, [#490](https://github.com/viko-nexus/organon/pull/490).
2. [x] **Resize and memory:** a drag handle, minimum and maximum width, and the width saved per
   page in the local preferences. Done 2026-12-24, [#491](https://github.com/viko-nexus/organon/pull/491).
3. [x] **Full page toggle:** the ⤢ button in the layer header, plus Esc and close behaviour.
   Done 2026-12-24, [#492](https://github.com/viko-nexus/organon/pull/492).
4. [x] **Setting:** "Open as: Layer / Full page" per page in Settings, plus settings-search
   entries; Layer becomes the default for all six. Done 2026-12-24, [#493](https://github.com/viko-nexus/organon/pull/493), with the
   QA fixes below.
5. [x] **E2E in the dev app** for each of the six pages:
   - opens as a layer;
   - resizes and keeps its width;
   - switches to full page and back;
   - the setting switches the mode;
   - a running terminal under the layer keeps running;
   - the chat pane stays usable.

   Done 2026-12-24 across six QA runs on local merges, in a throwaway HOME with fake `claude`
   and `security`. Fixes that landed in [#493](https://github.com/viko-nexus/organon/pull/493) before the merge:
   - **Terminal closed under the Mail layer (blocker).** The layer opened from the location
     before the next route's code had loaded. A second, live workspace layout then mounted inside
     the layer, and its ⌘W closed a terminal. The fix renders the layer from the route matches,
     and suspends the workspace as soon as a layer page is requested.
   - **Browser pane over the layer.** The pinch-zoom code wiped the layer cut-out whenever the
     webview's width changed, for example on a sidebar collapse. The browser registry is now the
     only writer of the webview clip, and it combines the zoom clip with the layer cut-out.
   - The covered workspace is `inert`. Expand on the chat pane closes the layer first. The
     workspace under the layer survives restarts and is dropped once it is deleted. Esc closes
     the layer after a click beside it.

   Known limits (the first two fixed in step 9):
   - ~~While a layer is open, the visible chat pane loses ⌘W and ⌘T.~~
   - ~~With the sidebar collapsed, the layer covers the sidebar toggle; ⌘B still works.~~
   - After a reload, the Browser tab can come back instead of the Terminal tab. This also
     happens on main before phase 22.

   Build and install: see [Install](#install-2026-12-24) below.
6. [x] **New projects go to the selected sidebar folder (owner bug, 2026-12-24).** A project's
   folder came only from its parent directory, so every repo added directly in `~/Projects`
   joined the folder for `~/Projects`. A sidebar folder can now be selected, with a highlight. A
   new project added by open, clone, create or template goes into the selected folder, or to the
   top level when none is selected. A row click selects a folder and never collapses it; the
   chevron toggles collapse. Done 2026-12-24, [#494](https://github.com/viko-nexus/organon/pull/494).
7. [x] **Settings → Projects follows the sidebar (owner request, 2026-12-24).** The list uses the
   sidebar's folders, order, names and icons, with hidden projects last. The project page shows
   General (Name, Icon, Location, Repository) and a closed Advanced section (branch prefix,
   naming instructions, worktrees, sparse checkout). Advanced opens by itself when a field
   differs from its default, on a matching search, or on a `?focus=` link. Done 2026-12-24,
   [#495](https://github.com/viko-nexus/organon/pull/495).

8. [x] **Owner fixes after install-495 (2026-12-24).** The owner found three problems that the
   earlier QA runs had missed, because those runs used the default layout, git workspaces and no
   Messages account:
   - **Messages was empty.** The layer painted over the hoisted messaging webview. The webview is
     now raised when its placeholder sits inside the layer, and it leaves the resize handle free.
     Done in [#499](https://github.com/viko-nexus/organon/pull/499).
   - **The layer looked like a split.** With the agent position set to Right, the layer started
     after the workspace's side panel. The owner then chose the design: the layer is a drawer
     attached to the sidebar, flush and full height, on the sidebar's surface, with a shadow on
     its right edge and the workspace to its right dimmed. A click on the dimmed area closes it.
     One shared width for all pages is remembered across restarts; Mail opens at least 800 px wide
     without overwriting it. The whole workspace under the drawer is inert, side panel included.
     Done in [#499](https://github.com/viko-nexus/organon/pull/499).
   - **A re-opened project kept its disk folder.** An existing project is now placed like a new
     one. A selected folder always wins; with no selection, a stored move is kept and an
     unassigned project goes to the top level. The context menu has Move to folder → Top level.
     Done in [#498](https://github.com/viko-nexus/organon/pull/498).

   QA run8 on a local merge with the owner's layout passed every check.

9. [x] **Two known limits of step 5 (2026-12-24).** While a drawer leaves the chat pane visible,
   ⌘W, ⌘⇧W and ⌘T reach that pane once focus is in it (a click on it or its tabs); in full page
   they stay off. With the sidebar collapsed, the drawer header shows the sidebar toggle. Done
   2026-12-24, [#503](https://github.com/viko-nexus/organon/pull/503); dev-app E2E with the
   owner's layout passed. Left as is: going from full page back to the drawer keeps the last
   focus on the chat pane, so ⌘W can close a chat tab without a new click.

## Install (2026-12-24)

**install-503** is built from main [`6a92a8e339`](https://github.com/viko-nexus/organon/commit/6a92a8e339ae197d3cb8cc93d0a9559329382e44)
and holds step 9 ([#503](https://github.com/viko-nexus/organon/pull/503)) and Codex on the Rust
switch ([#502](https://github.com/viko-nexus/organon/pull/502), D-117). It was installed and
verified 2026-12-25 00:59 through the normal gates: signature, bundle hashes, local API, Rust chat
read and profile migration pass; the switch lists `claude 9router opencode codex`. The owner used
the installed app on 2026-12-25: a Codex chat and the page layers work, and phase 22 is accepted. Its
rollback bundle (the PR 499 build) was removed in a later cleanup (checked 2026-12-31).

### install-499

**install-499** is built from main [`e2a125f568`](https://github.com/viko-nexus/organon/commit/e2a125f568e659deb61343f97bc681b72254bf3f)
and holds #498 and #499 on top of install-495. It was installed and verified at 21:18 through the
normal gates, with no force:
- signature, bundle hashes, local API, Rust chat read and terminals all pass;
- the native chat switch still lists `claude 9router opencode`.

The installed UI has not been exercised by hand. Its rollback bundle (the PR 495 build) was removed
after install-503.

### install-495

install-495 is built from main [`1284519dba`](https://github.com/viko-nexus/organon/commit/1284519dbaae6467ac36b0bb8739380cf4ec369c)
and holds #486 to #495.
- The candidate passed the build check: signature and bundle hashes.
- The installer then waited on the "owner at the Mac" gate. The owner ordered the install
  forced, so the gate was skipped for this one install; the "chats idle" and "no terminal" gates
  still held.
- Installed at 19:25. Signed by Organon Local Signing, `codesign --verify --deep --strict` passes,
  and `app.asar` matches the candidate.
- The reopened app then waited on the macOS Keychain prompt, so the installer's own service
  check (local API, Rust chat read, terminals) could not finish. The installer was stopped before
  its automatic rollback, so the new app stays installed.
- The owner answered the prompt, and the installer's service check then passed:
  - the local API answers;
  - the Rust chat read works;
  - terminals run in Rust;
  - the native chat switch still lists `claude 9router opencode`.

  The installed UI has not been exercised by hand.
- Its rollback bundle (the PR 483 build) was removed in a later cleanup (checked 2026-12-31).

## Owner answers (2026-12-24)

1. The layer is the default.
2. Full page covers the chat pane too.
3. One setting per page.

Recorded as [D-115](../product/decisions.md#d-115--2026-12-24--sidebar-pages-open-as-a-layer-by-default).

## Not planned

Moving these pages into workspace panes or tabs. The layer is a view mode, not a new pane kind.
