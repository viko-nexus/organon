# Browser engine

Status: research done 2026-11-22. The owner accepted the recommendation the same day (D-57).

The owner's requirement ([D-56](../product/decisions.md#d-56--2026-11-22--the-rebuild-keeps-chromium-in-the-app-and-lives-in-app-rs)):
Chromium runs inside the app. The browser pane, agents driving it, and Chrome extensions all stay.
CEF is allowed.

Organon code links point at commit
[`973612f`](https://github.com/viko-nexus/organon/commit/973612f2d884aa500b713ff49446387b3888aa56).
Vendor and issue links carry the date they were read or posted.

## What has to keep working

| Feature | In Organon today |
|---|---|
| Browser pane in Chromium, several per workspace | A `<webview>` per pane, managed in [browser-manager.ts](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/lib/browser/browser-manager.ts) |
| Agents drive the pane over the DevTools Protocol | `wc.debugger.attach("1.3")` ([browser-manager.ts L578](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L578)), with a shim that shows Playwright one page ([cdp-target-shim.ts](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts)) |
| Chrome extensions, installed from the Web Store | `electron-chrome-extensions` and `electron-chrome-web-store` ([package.json L56-L57](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/package.json#L56-L57)) |
| Messages: one isolated profile per account | One `<webview>` and partition per account ([messagesWebviews.ts L84](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/renderer/lib/messages/messagesWebviews/messagesWebviews.ts#L84)) |
| H.264 and AAC playback | Electron builds with `proprietary_codecs = true` ([electron all.gn L62-L63](https://github.com/electron/electron/blob/bd44989ca6/build/args/all.gn#L62-L63), 2026-11-17) |
| Chrome cookie import into a profile | [chrome-cookie-import.ts](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/lib/browser/chrome-cookie-import.ts) |

Electron alone does not give full extension support: it "does not support arbitrary Chrome
extensions from the store" and "only supports loading unpacked extensions"
([extensions.md L10, L16](https://github.com/electron/electron/blob/622e4ea9b4/docs/api/extensions.md),
2026-11-05). Organon fills that gap with the two libraries above, and it works today.

## Options

1. **Tauri 2, WKWebView only.** Ruled out: no DevTools Protocol, extensions "Unsupported" on macOS
   ([analysis](analysis.md#not-safe-no-equivalent-on-macos)).
2. **Tauri 2 UI in WKWebView, with a CEF view for each browser pane.**
3. **Tauri 3 with its CEF runtime,** so every webview is Chromium.
4. **A Rust app on the `cef` crate directly,** without Tauri.
5. **A thin Electron shell with a Rust core.** Electron keeps windows, web views, extensions and
   the DevTools Protocol. Rust takes everything behind them.

## CEF facts that decide it

Extensions:

- Extensions work only in Chrome-style browsers: "The Chrome extension API is supported with
  Chrome style browsers/windows only"
  ([cef-announce](https://groups.google.com/g/cef-announce/c/s1WaovAopFo), 2024-05-04).
- On macOS, a browser embedded in our own view is never Chrome style: "Alloy style will always be used if
  |windowless_rendering_enabled| is true or if |parent_view| is provided"
  ([cef_types_mac.h L151-L152](https://github.com/chromiumembedded/cef/blob/fdd36e8461/include/internal/cef_types_mac.h#L151-L152)).
- Alloy style "only supports extension APIs that are required by the embedded components like the
  PDF Viewer" ([#4255](https://github.com/chromiumembedded/cef/issues/4255), 2026-08-26).
- With CEF's own views, "a Chrome style Window can host at most one Chrome style BrowserView"
  ([cef_types_runtime.h L49-L58](https://github.com/chromiumembedded/cef/blob/b00d59c2b4/include/internal/cef_types_runtime.h#L49-L58)).
- Installing is through `chrome://extensions/` or `--load-extension`; "We won't implement
  extension-related API at this time" ([#3285](https://github.com/chromiumembedded/cef/issues/3285)).
  An install API is still an open request ([#3450](https://github.com/chromiumembedded/cef/issues/3450)).
  Whether the Web Store's install button works in current CEF: not found.
- Extension popups are slow on Apple Silicon: "every extension action popup blocks its renderer
  for … (2000 ms)" ([#4350](https://github.com/chromiumembedded/cef/issues/4350), open, 2026-11-07).

DevTools Protocol:

- Per browser, without a debugging port: `SendDevToolsMessage`, `ExecuteDevToolsMethod` and
  `AddDevToolsMessageObserver` do "not require an active DevTools front-end or remote-debugging
  session" ([cef_browser.h L621-L623](https://github.com/chromiumembedded/cef/blob/a093597c91/include/cef_browser.h#L621-L623)).
- Playwright `connectOverCDP` against the Chrome runtime: "it works out of the box"
  ([#3684](https://github.com/chromiumembedded/cef/issues/3684), 2024-04-24).
- In Alloy style, `window.open('about:blank')` "stalls" once a CDP client has turned on
  auto-attach ([#4308](https://github.com/chromiumembedded/cef/issues/4308), open, 2026-10-12).

Profiles and cookies:

- Each request context can have its own `cache_path` under `root_cache_path`
  ([cef_types.h L546-L550](https://github.com/chromiumembedded/cef/blob/a093597c91/include/internal/cef_types.h#L546-L550)),
  and "Browser objects with different request contexts will never be hosted in the same render
  process" ([cef_request_context.h L96-L97](https://github.com/chromiumembedded/cef/blob/d771b259f4/include/cef_request_context.h#L96-L97)).
- Cookies can be set with explicit attributes
  ([cef_cookie.h L90-L91](https://github.com/chromiumembedded/cef/blob/49a34d9160/include/cef_cookie.h#L90-L91)).

Codecs:

- "By default, CEF/Chromium builds have proprietary codecs (H.264/AAC) disabled"
  ([#3559](https://github.com/chromiumembedded/cef/issues/3559), open). Turning them on means
  building CEF with `proprietary_codecs=true ffmpeg_branding=Chrome` and taking on the patent
  licensing.
- A CEF build needs "At least 16GB of RAM and 200GB of free disk space"
  ([automated_build_setup.md L114](https://github.com/chromiumembedded/cef/blob/a4bed29cda/docs/automated_build_setup.md#L114)).
  The owner's Mac has 16 GB.

Rust and Tauri:

- Tauri's CEF runtime exists only in Tauri 3 alpha: "The CEF runtime is new in the Tauri 3.0
  alpha and is not available in Tauri 2.0" ([v3 docs](https://v3.tauri.app/develop/cef/),
  2026-09-13). Latest `tauri-runtime-cef` is 3.0.0-alpha.7, 2026-11-06
  ([crates.io](https://crates.io/crates/tauri-runtime-cef)).
- It has a DevTools Protocol API (`WebviewCefExt`). Several webviews per window are behind the
  `unstable` feature. Its alpha.2 changelog lists `browser_extensions_enabled` and
  `extensions_path` among the attributes it "cannot honour"
  ([CHANGELOG](https://raw.githubusercontent.com/tauri-apps/tauri/v3/crates/tauri-runtime-cef/CHANGELOG.md)).
- The `cef` crate is 156.7.0+156.0.31, 2026-11-19; CEF stable is 158.0.3, 2026-11-20
  ([crates.io](https://crates.io/crates/cef), [CEF builds](https://cef-builds.spotifycdn.com/index.json)).
  It supports macOS ARM64 ([cef-rs](https://github.com/tauri-apps/cef-rs)); no example puts
  several browsers in one window.
- On macOS, CEF needs its own `NSApplication` subclass
  ([cef_application_mac.h](https://raw.githubusercontent.com/chromiumembedded/cef/master/include/cef_application_mac.h)),
  cannot use `multi_threaded_message_loop`, and needs five helper app bundles.
- WKWebView and CEF in one Tauri window has been shipped once in public (atrium,
  [blog](https://getatrium.dev/blog/embedding-real-browser-tauri), 2026-05-22). It took custom
  hit-testing, swizzling a wry class, a reworked message pump, and "about 170MB" more bundle.

## Side by side

| Must keep | 2. Tauri 2 + CEF views | 3. Tauri 3 CEF runtime | 4. `cef` crate | 5. Electron shell + Rust core |
|---|---|---|---|---|
| Chromium inside the app | Yes | Yes | Yes | Yes |
| Agents over the DevTools Protocol | Yes; Alloy popup stall (#4308) | Yes | Yes | Yes, as today |
| Extensions in the browser pane | No: an embedded view is Alloy | Not honoured per webview | One Chrome-style pane per window, no install API | Yes, as today |
| Several browser panes | Yes, Alloy | `unstable` feature | Yes, Alloy only | Yes, as today |
| Messages, one profile per account | WKWebView data stores (macOS 14+) | Request contexts | Request contexts | Partitions, as today |
| H.264 and AAC in Chromium | Only with our own CEF build | Only with our own CEF build | Only with our own CEF build | Yes |
| Maturity | One public example | Alpha, about ten weeks old | Bindings active; we own the rest | Electron 44, in use today |
| What is Rust | Core and shell | Core and shell | Everything | Core; the shell stays TypeScript |

## Recommendation: option 5

A thin Electron shell with a Rust core is the only option that keeps all four of the owner's
musts today, on evidence:

- **Rust takes** host-service, terminals, git and worktrees, files, the database, process control
  and the resource guard, the local API, automations, port tools and remote access.
- **Electron keeps, in TypeScript,** windows, the browser pane, Messages web views, extensions,
  the DevTools Protocol bridge, and OS hooks: tray, notifications, sleep and wake, Keychain.
- **The UI** stays React + Vite, as it is in Organon (electron-vite and Vite,
  [package.json L236](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/package.json#L236),
  [L301](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/package.json#L301)).
- **Agents** keep `chat-runtime` in TypeScript, in a child process Electron starts with
  `ELECTRON_RUN_AS_NODE`, as host-service is started today
  ([host-service-coordinator.ts L1079](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L1079)).
  The Claude Agent SDK and the ACP adapters run on the same runtime as now, so no agent feature is
  lost, and no separate Node or Bun binary is shipped. The Rust core talks to that process.

What this gives up: the Electron shell's memory stays. D-06 measured about 450 MB for the official
app's shell. What Rust saves sits in the backend processes and has not been measured.

## When to look at CEF again

Re-check option 3 when all of these hold:

- Tauri's CEF runtime is in a stable Tauri release.
- CEF supports extensions in an embedded pane, or ships an install API
  ([#3450](https://github.com/chromiumembedded/cef/issues/3450)).
- H.264 and AAC are solved: a CEF build of our own on a machine that can build it, with the
  licensing looked at.

A short CEF spike can run earlier to check the open points: the `cefsimple` example from cef-rs in
Chrome style, an extension installed from the Web Store, and Playwright attached over the
DevTools Protocol.
