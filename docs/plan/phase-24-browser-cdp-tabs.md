# Phase 24 · Browser tabs over CDP

**Status: approved 2026-12-26 by the owner (D-125). In progress.**

## Request

On 2026-12-26 the owner sent a screenshot of an agent that had to leave Organon's browser pane:
"Panel browser Organon tidak bisa membuka tab pop-up, jadi saya pindah ke Chromium milik
Playwright." The owner wrote: "organon belum support open tab browser ketika agent menjalankan
playwright". The screenshot is not stored in the repo.

Agents are told to run browser tests in Organon's own browser (`organon browser open` and
`organon browser cdp`, then Playwright's `chromium.connectOverCDP`). When a test opens a second tab,
that rule breaks, and the agent falls back to its own Chromium.

## How it works today (main `b5b1401167`)

- A pane's CDP endpoint shows the pane as a single `page` target on purpose
  ([cdp-target-shim.ts L1-L15](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts#L1-L15)).
- `Target.createTarget`, which Playwright's `context.newPage()` sends, does not make a tab. It hands
  back the same pane and navigates it
  ([cdp-target-shim.ts L124-L134](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts#L124-L134)).
- A page's `window.open` or `target="_blank"` link opens a new pane next to it
  ([browser-manager.ts L1191-L1213](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L1191-L1213)).
  That pane has its own webContents and its own CDP endpoint. The CDP session that is already
  connected is not told about it, so Playwright's `popup` event never fires and the test cannot
  reach the new tab.
- A named `window.open(url, name)` opens a new pane each time instead of reusing the tab with that
  name. Only OAuth sign-in and `about:` URLs open as real popup windows, which keep `window.opener`
  ([popup-window.ts L95-L108](https://github.com/viko-nexus/organon/blob/b5b1401167/app/apps/desktop/src/main/lib/browser/popup-window.ts#L95-L108)).

## Scope (D-125)

1. Panes opened from a pane, by its page or by CDP, show up as more `page` targets on the same CDP
   endpoint: `Target.targetCreated`, `Target.attachedToTarget` with their own session when
   auto-attach is on, `Target.getTargets` lists them, and the session's messages go to that pane's
   debugger. Playwright's `popup` event and `context.pages()` work.
2. `Target.createTarget` opens a new pane (a new tab) and answers its target id, so
   `context.newPage()` gives a new tab. `Target.closeTarget` closes only a pane that CDP created;
   the pane the endpoint belongs to and panes the user opened stay.
3. Named tabs: `window.open(url, name)` with a name that a pane opened from the same pane already
   has navigates that pane instead of opening another, as browsers do. `window.opener` across panes
   is not supported: each pane is its own webContents. This is stated in the browser skill.
4. Behind an off flag until a dev-app E2E with Playwright `connectOverCDP` passes; then a switch
   PR turns it on.

Not in scope: real popup windows for named tabs (they would keep `window.opener` but change the
pane layout the owner uses); CDP access across workspaces (each endpoint stays scoped to its
workspace).

## Steps

- [x] 24-1: multi-target shim behind the flag: child panes as targets, per-target sessions, routing,
  `createTarget` opens a pane, `closeTarget` for CDP-created panes. Unit tests for the shim.
  Done 2026-12-26 in [#629](https://github.com/viko-nexus/organon/pull/629) (24-1 and 24-2 in one PR).
- [x] 24-2: named tabs reuse their pane, behind the same flag. Unit tests. Done 2026-12-26 in [#629](https://github.com/viko-nexus/organon/pull/629).

### How 24-1 and 24-2 are built

- **Flag.** On only while the file `next-browser-tabs` exists in `ORGANON_HOME_DIR`
  (`browserTabsOn` in `cdp-tab-targets.ts`). With the file absent, nothing changes: the new-window
  payload has no pane id and the single-pane shim answers `Target.*` as before. The switch PR
  (24-4) turns it on by default with a `next-browser-tabs-off` file.
- **Who opened what.** With the flag on, main names each new pane (`pane-<uuid>`) when it asks the
  renderer for a tab, and records its opener. The renderer uses that id for the new pane. An entry
  is dropped when its pane unregisters; a pane that never registers is dropped after 60 s. When a
  pane closes, its children move to its own opener.
- **Targets.** A CDP session of pane P lists every pane that P opened, directly or through another
  child, in P's workspace, as a further `page` target in P's browser context. A tab opened by the
  page has `openerId`, so Playwright's `popup` event fires; a tab from `Target.createTarget` has
  none. Each child gets its own flatten session (`pane-session-<pane>`), mapped to that pane's own
  debugger; its events come back tagged with that session. `Target.*` on a child session never
  reaches its debugger.
- **One debugger per pane.** A child pane that has its own CDP session is listed with
  `attached: true` and is not attached; `attachToTarget` on it fails. While a session holds a child
  pane's debugger, a CDP session on that pane itself is refused as busy.
- **createTarget** opens a pane next to P (scheme allowlist applies) and answers its target id once
  the pane registered and, with auto-attach on, after its `attachedToTarget`. It fails after 10 s
  if the pane never registers.
- **closeTarget (option A).** A child opened during this CDP session, by P's page or by
  `createTarget`, may be closed. A tab an earlier session created is not: the user may be using it. P itself and panes that existed before the session never are. A
  popup the user clicks open in P while a session is active also counts as opened during the
  session; this is accepted. On client disconnect nothing is closed.
- **Named tabs.** `window.open(url, name)` with a valid name (not empty, not starting with `_`)
  that a live pane opened from the same pane already has loads the URL in that pane instead of
  opening another. The name is cleared when the pane closes. `window.opener` across panes is not
  supported: each pane is its own webContents. Reusing a named tab does not bring it to the front.
- **Opening and closing a tab whose opener is hidden (24-3 findings F2, F3).** Before, main asked
  for a new tab with a `new-window:<pane>` event and for a close with `close-pane:<pane>`. Only the
  opener pane's own component listened
  ([usePersistentWebview.ts L86](https://github.com/viko-nexus/organon/blob/cd8edb6e8a/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/hooks/usePersistentWebview/usePersistentWebview.ts#L86),
  [L122-L129](https://github.com/viko-nexus/organon/blob/cd8edb6e8a/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/hooks/usePersistentWebview/usePersistentWebview.ts#L122-L129)), and a pane in a hidden tab is not mounted
  ([Workspace.tsx L74-L83](https://github.com/viko-nexus/organon/blob/cd8edb6e8a/app/packages/panes/src/react/components/Workspace/Workspace.tsx#L74-L83)).
  So a hidden pane opened nothing, `createTarget` timed out, and `closeTarget` answered
  `success: true` while the pane stayed. With the flag on, main now sends both through the pane
  layout channel, which the window handles whether or not the pane is mounted: a new op
  `openBrowserTab` adds the tab after its opener's and starts its guest at once, and `close` is
  the existing op. `closeTarget` answers success only after the pane unregistered (5 s limit).
- **Root-session events (24-3 finding B1, older than this phase).** Electron tags root-session
  events with `sessionId: ""`. The shim kept the `""`
  ([cdp-target-shim.ts L189](https://github.com/viko-nexus/organon/blob/cd8edb6e8a/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts#L189)), so root page
  events reached the client with no session and Playwright's `connectOverCDP` never resolved.
  It now treats `""` as no session, with the flag on or off.
- **Known limit.** A hidden background tab that no session has attached can be evicted by the
  renderer. When it comes back it is a plain pane: it is no longer listed as a target and its name
  is not reused.
- [ ] 24-3: dev-app E2E with Playwright `connectOverCDP` against a pane: `context.newPage()`,
  `page.waitForEvent("popup")` on a `target="_blank"` click and on `window.open`, a named
  `window.open` twice reuses one tab, `page.close()` on a CDP-made tab closes only that pane,
  the user's pane survives a client disconnect, and a second workspace's panes are never listed.
- [ ] 24-4: switch PR, browser skill and docs, build and install.

## Risks

- A target list that names the wrong webContents would let a client drive a pane it should not.
  Every child target must belong to the same workspace as the endpoint's pane.
- Closing panes from CDP must never close the user's own pane or one the user opened.
