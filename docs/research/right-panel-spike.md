# Spike: a right-side Session panel on Servers, Mail and Messages (2026-11-22)

The owner asked whether Servers, Mail and Messages could get a right-side panel toggle to open
files and folders and a CLI or AI chat. This spike only read the code; nothing was built.

## What the code shows (at [40f2362](https://github.com/viko-nexus/organon/tree/40f236292))

- Files, terminal and chat panes live inside one workspace route. The layout reads the route's
  `workspaceId` and remounts per workspace
  ([layout.tsx L34-45](https://github.com/viko-nexus/organon/blob/40f236292/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/layout.tsx#L34-L45)).
- The page keeps its pane state in the URL (`Route.useSearch()` and `navigate`)
  ([page.tsx L214](https://github.com/viko-nexus/organon/blob/40f236292/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/page.tsx#L214)).
  The page is 894 lines with 11 providers.
- 32 files under the workspace route read `useWorkspace()`, so a pane needs a `WorkspaceProvider`
  for a real workspace.
- The right pane kinds are files, diff, pages, browser, desktop, mobile and terminal
  ([types.ts](https://github.com/viko-nexus/organon/blob/40f236292/app/apps/desktop/src/renderer/routes/_authenticated/_dashboard/v2-workspace/%24workspaceId/components/RightPaneNewTab/types.ts)).
- A project-less Session already exists (the **+** of SESSIONS in the sidebar) and is the natural
  thing for such a panel to show.

## Finding

The panes cannot simply be placed on another page. A panel needs:

1. a Session workspace to bind to, created on first use and kept;
2. the panes it shows (chat, terminal, files) to take their state from props or a store instead of
   the URL;
3. unmounting when the panel is closed, so no agent or shell keeps running (see D-47).

Step 2 touches the workspace page and its panes: a medium to large refactor with a risk of
regressions in the main workspace view.

## Recommendation

- Not now. The two needs are covered more cheaply:
  - AI chat with context: **Ask AI** on a server opens a Session whose prompt already has the
    server and its last reading (shipped 2026-11-22).
  - CLI on a server: the server's terminal side panel (shipped 2026-11-22).
- Revisit when a concrete flow needs a chat beside Mail or Messages. Note that mail or chat text
  sent to an agent leaves this Mac for the AI provider.
