# Phase 22 · Sidebar pages open as a resizable layer over the workspace

**Status: approved 2026-12-24 by the owner (answers below). Not started.**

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

1. [ ] **Layer shell:** a layer container in the dashboard layout that renders the six routes over
   the workspace instead of replacing it. Opening and closing work, and the workspace stays
   mounted. Behind a setting that is off.
2. [ ] **Resize and memory:** a drag handle, minimum and maximum width, and the width saved per
   page in the local preferences.
3. [ ] **Full page toggle:** the ⤢ button in the layer header, plus Esc and close behaviour.
4. [ ] **Setting:** "Open as: Layer / Full page" per page in Settings, plus settings-search
   entries; Layer becomes the default for all six.
5. [ ] **E2E in the dev app** for each of the six pages:
   - opens as a layer;
   - resizes and keeps its width;
   - switches to full page and back;
   - the setting switches the mode;
   - a running terminal under the layer keeps running;
   - the chat pane stays usable.

   Then build and install.

## Owner answers (2026-12-24)

1. The layer is the default.
2. Full page covers the chat pane too.
3. One setting per page.

Recorded as [D-115](../product/decisions.md#d-115--2026-12-24--sidebar-pages-open-as-a-layer-by-default).

## Not planned

Moving these pages into workspace panes or tabs. The layer is a view mode, not a new pane kind.
