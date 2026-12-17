# Rust + TypeScript rebuild: analysis

Status: analysis only, 2026-11-22. Nothing is built yet. Decisions:
[D-55](../product/decisions.md#d-55--2026-11-22--a-rust--typescript-rebuild-may-be-built-beside-organon)
and [D-56](../product/decisions.md#d-56--2026-11-22--the-rebuild-keeps-chromium-in-the-app-and-lives-in-app-rs).

This analysis was written for a Tauri shell with WKWebView. The owner then required Chromium
inside the app (D-56), and [browser-engine.md](browser-engine.md) recommends a thin Electron shell
with a Rust core. With that shell, the rows below that depend on WKWebView need no work, and the
"Not safe" features keep working as they do in Organon.

## What this is, and what it is not

- **It is** a second app, built beside Organon, that does the same things and looks the same. Its
  core is Rust; its UI is TypeScript (React + Vite). The shell is chosen in
  [browser-engine.md](browser-engine.md).
- **It is not** a migration. `app/` stays TypeScript and Organon stays the app in use until the
  rebuild matches it feature for feature. Nothing in `app/` is switched to Rust in place.
- "The same" means the same features and behaviour, not the same code. Where a feature cannot be
  rebuilt the same way, this document says so (see [Not safe](#not-safe-no-equivalent-on-macos)).

All code links below point at commit
[`0233ef1`](https://github.com/viko-nexus/organon/commit/0233ef133f48b8c8ceec329c5ca24a34cd48b261).

## What was measured

### Static analysis with rust-anything

`rust-anything analyze app --json` (rust-anything 3.2.0,
[crates.io](https://crates.io/crates/rust-anything)) was run on `app/` at `0233ef1`. The JSON
output is 44 MB and is not committed. What it found:

| | Count |
|---|---|
| Workspace packages | 26 |
| Source files / test files / UI files | 6,602 / 1,853 / 1,889 |
| Lines | 642,230 |
| Units | 3,823 |
| Ready (the tool's best grade; 947 of these still carry risks) | 1,421 |
| Caution (portable, with risks to handle by hand) | 306 |
| Blocked | 3 (`cli-framework` config and dev loader, `cli/scripts`: dynamic code) |
| Keep (UI and editor code that stays TypeScript) | 2,093 |

The counts include upstream cloud code that Organon keeps but does not run, some of it held under
D-42. The largest is `packages/trpc` (64,245 lines): upstream's cloud API with routers such as
`billing`, `leaderboard`, `organization` and `admin`, on `@organon/db`
([trpc.ts L3](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/packages/trpc/src/trpc.ts#L3)). Organon's apps import it for types and a
few constants and schemas only. Parts of `auth`, `db`, `email` and `cloud-client` are the same kind
of code. The rebuild does not need any of it.

Lines by package, for the packages the rebuild needs most:

| Package | Ready | Caution | Keep |
|---|---|---|---|
| `apps/desktop` | 50,140 | 57,516 | 246,590 |
| `host-service` | 21,805 | 58,772 | 0 |
| `shared` | 19,334 | 5,486 | 0 |
| `cli` | 14,646 | 4,654 | 456 |
| `chat-runtime` | 3,603 | 10,043 | 0 |
| `workspace-fs` | 2,499 | 3,758 | 0 |
| `pty-daemon` | 2,085 | 1,569 | 0 |
| `ui`, `chat-ui`, `panes` | 2,406 | 1,757 | 31,315 |

Risks the tool found, counted as units that carry the risk. In the 306 caution units: callbacks
212, exceptions 174, async 172, ordered collections 155, **string offsets 109 (high)**, clock and
random 107, JSON 75, dynamic typing 49, class inheritance 38, number semantics 33, **regex syntax
29 (high)**, **dynamic regex 10 (high)**, reflection 10, generators 3. Across all units the two
high risks are wider: string offsets in 543 units (259 ready, 173 keep, 109 caution, 2 blocked)
and regex syntax or dynamic regex in 126.

Of 92 npm dependencies it looked up, 12 have a good Rust match (for example `better-sqlite3` →
`rusqlite`, `chokidar` → `notify`, `undici` → `reqwest`), 3 a partial one, and 77 none known:

- `drizzle-orm`, used by 129 units: "an ORM's dynamic queries need redesign".
- `zod`, used by 125 units: "Schemas become types plus validation; error messages will differ."
- `hono`, used by 3 units: "Middleware ports by hand."
- No known match, among others: `@trpc/server` (77 units), `superjson`, `node-pty`,
  `@anthropic-ai/claude-agent-sdk`, `@modelcontextprotocol/sdk`, `simple-git`, `@parcel/watcher`,
  `@xterm/headless`.

"Ready" is the tool's reading of a unit in isolation. It does not mean the unit is worth moving to
Rust: most ready units in `apps/desktop` are renderer helpers that stay in the TypeScript UI anyway.

### How the UI talks to the rest today

- The renderer calls the Electron main process through `trpc-electron`
  ([package.json L295](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L295)):
  about 40 routers under `apps/desktop/src/lib/trpc/routers`, called from 242 renderer files.
- It calls host-service over HTTP and WebSocket through `@organon/workspace-client` and
  `@organon/host-client` from 115 renderer files. host-service is a Hono server
  ([serve.ts L151](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/packages/host-service/src/serve.ts#L151))
  with 33 tRPC router folders, and a test keeps it free of Electron
  ([no-electron-coupling.test.ts L52](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/packages/host-service/src/no-electron-coupling.test.ts#L52)).
- Electron runs host-service as a separate Node process
  ([host-service-coordinator.ts L976](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/host-service-coordinator.ts#L976)).

So there are two boundaries. host-service is already a stand-alone HTTP server. The main process
is not: it is Electron APIs behind tRPC.

### Facts checked in vendor docs

| Fact | Source |
|---|---|
| Tauri renders with WebKit on macOS: "Tauri uses WebKit on macOS (through WKWebView". Not Chromium. | [Tauri webview versions](https://v2.tauri.app/reference/webview-versions/) |
| Several webviews in one window (`Window::add_child`, `WebviewBuilder`) need the `unstable` cargo feature. | [docs.rs Window](https://docs.rs/tauri/latest/tauri/window/struct.Window.html), [docs.rs WebviewBuilder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewBuilder.html) |
| Browser extensions: `browser_extensions_enabled` and `extensions_path` are "Unsupported" on macOS. | [docs.rs WebviewBuilder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewBuilder.html) |
| Per-webview storage on macOS: `data_store_identifier`, "Available on macOS >= 14". | [docs.rs WebviewBuilder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewBuilder.html) |
| No Chrome DevTools Protocol in wry; devtools "will call private functions on macOS". | [docs.rs wry WebViewBuilder](https://docs.rs/wry/latest/wry/struct.WebViewBuilder.html) |
| Sidecars: "Binaries are executables written in any programming language." | [Tauri sidecar](https://v2.tauri.app/develop/sidecar/) |
| Official plugins include Autostart, Clipboard, Deep Linking, Dialog, Global Shortcut, Notifications, Shell, SQL, Store, Updater, Window State, Single Instance. The tray is the `tray-icon` feature of core Tauri. | [Tauri plugins](https://v2.tauri.app/plugin/), [system tray](https://v2.tauri.app/learn/system-tray/) |
| Claude Agent SDK is "programmable in Python and TypeScript"; other languages "run the CLI as a subprocess". | [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview) |
| Electron's `webContents.debugger` is "An alternate transport for Chrome's remote debugging protocol." | [Electron debugger](https://www.electronjs.org/docs/latest/api/debugger) |

## Proposed shape

| Layer | Organon today | Rebuild |
|---|---|---|
| Window and OS | Electron 44 main process | Thin Electron shell, recommended in [browser-engine.md](browser-engine.md); first written for Tauri 2 |
| UI | React 19 + Vite in Electron's Chromium | The same React + Vite code, in Chromium |
| UI ↔ core | `trpc-electron` | Shell calls stay on Electron IPC; core calls go to the Rust core over HTTP and WebSocket, behind clients with the same shape |
| Workspaces, git, terminals, files | host-service on Node | Rust (tokio, axum) |
| Agents (Claude, Codex; Pi until 2026-12-17) | `chat-runtime` inside host-service, on Node | Ported to the Rust host (D-95, phase 20); was "unchanged, in its own TypeScript process" ([browser-engine.md](browser-engine.md#recommendation-option-5)) |
| Local database | SQLite through `better-sqlite3` + Drizzle | SQLite through `rusqlite`, a new schema layer |

## Feature by feature

### Safe in Rust

These have a mature Rust route and no tie to Chromium.

| Feature | Today | In the rebuild |
|---|---|---|
| Terminal backend | `node-pty` ([package.json L64](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L64)), `pty-daemon` | A Rust PTY crate; xterm.js stays in the UI. Crate choice not checked yet. |
| Process control, resource guard | `SIGSTOP`/`SIGCONT` ([resource-guard.ts L127](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/resource-guard/resource-guard.ts#L127)), `macos-process-metrics` | Rust calls the same macOS process APIs directly. |
| Git and worktrees | `simple-git`, which runs the `git` CLI | Run the `git` CLI from Rust, the same way. |
| File watching | `@parcel/watcher` ([package.json L50](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L50)) | `notify` (rust-anything: good match for `chokidar`). |
| SQLite | `better-sqlite3` ([package.json L52](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L52)) | `rusqlite` (good match). The Drizzle schema and migrations are rewritten. |
| Tray, notifications, dialogs, clipboard, shortcuts, autostart, deep links, window state, single instance | Electron APIs | Official Tauri plugins and the `tray-icon` feature. |
| Port scanner, port forwards, remote access | Shell commands and sockets | The same commands from Rust. |
| Secrets | Electron `safeStorage` ([mail/index.ts L28](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/mail/index.ts#L28)) | macOS Keychain from Rust. Secrets Organon already stored are entered again, not decrypted. |

### Caution: works, needs a spike or a design first

| Feature | Why | What to check |
|---|---|---|
| Local API and host-service | Hono + tRPC. `@trpc/server` has no known Rust match (77 units); host-service is 58,772 caution lines against 21,805 ready. | axum, with the tRPC procedures rebuilt as plain routes or commands. The largest single piece of work. |
| Reusing the UI | 242 renderer files call `electronTrpc`; 115 call the host-service clients. | A client with tRPC's shape over Tauri `invoke`, so the components do not change. Types come from Rust; tool not chosen yet. |
| Messages (WhatsApp, Telegram, Google Chat) | One `<webview>` per account, each with its own partition ([messagesWebviews.ts L84](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/renderer/lib/messages/messagesWebviews/messagesWebviews.ts#L84)). | `data_store_identifier` per account (macOS 14+) and child webviews (`unstable` feature). Whether each site signs in and shows its badge in WKWebView: not checked. |
| Agents and chat | Claude runs through the Claude Agent SDK ([createClaudeAdapter.ts L1](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/packages/chat-runtime/src/harness/claude/createClaudeAdapter/createClaudeAdapter.ts#L1)). The ACP adapters for Claude, Codex and Pi ([package.json L47-L66](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L47-L66)) are separate programs that `chat-runtime` starts over stdio ([rpcClient.ts L37](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/packages/chat-runtime/src/harness/acp/rpcClient/rpcClient.ts#L37)). `chat-runtime` runs inside the host-service process today (14 files in `host-service/src/chat-v3`). | ACP agents: Rust can start them and speak ACP over stdio, as `chat-runtime` does. The Claude SDK path needs TypeScript: keep it as a Node or Bun sidecar, which adds a process boundary that does not exist today. Driving `claude -p` from Rust instead loses what the SDK gives and is not recommended. |
| Terminal rendering | Each xterm pane holds one WebGL context ([setup.ts L116](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/lib/electron-app/factories/app/setup.ts#L116)). | xterm.js WebGL in WKWebView with many panes: not measured. |
| Text ranges, search, diff offsets | 109 string-offset risks: JavaScript counts UTF-16 units, Rust counts UTF-8 bytes. | Keep that code in TypeScript. If a part moves to Rust, convert offsets at the boundary. |
| Regex | 39 high regex risks: JavaScript and Rust regex engines differ on Unicode and lookaround. | Keep regex-heavy code in TypeScript, or test it on real text. |
| Data | Drizzle (partial match) and Electron session data. | Own data folder. Import from Organon read-only; never write to Organon's data. |
| Sleep and wake for automations | `powerMonitor` ([automations/index.ts L40](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/automations/index.ts#L40)) | No Tauri plugin in the official list. Needs macOS sleep and wake notifications from Rust. |
| Mail | `imapflow` and `nodemailer` ([package.json L60-L65](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L60-L65)) | Rust IMAP and SMTP crates: not checked. |
| Keyboard layout | `native-keymap` ([package.json L62](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L62)) | macOS input source APIs from Rust. |
| Chrome history and cookie import | Reads Chrome's SQLite file ([chrome-cookie-import.ts L281](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/chrome-cookie-import.ts#L281)), reads Chrome's key from the Keychain with `security find-generic-password` and decrypts each cookie with PBKDF2 and AES-128-CBC ([L82-L141](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/chrome-cookie-import.ts#L82-L141)). | All of it can be rebuilt in Rust. Putting the cookies into a WKWebView store: not checked. |
| Page screenshots | `capturePage` ([browser-manager.ts L992](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L992)) | WKWebView snapshots, including of hidden panes: not checked. |

### Not safe: no equivalent on macOS

| Feature | Today | Why it does not carry over |
|---|---|---|
| Agents driving the browser pane | The pane is a Chromium `<webview>` and agents attach to it over the DevTools Protocol ([browser-manager.ts L578](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/browser-manager.ts#L578)), with a shim so Playwright and browser-use see one page ([cdp-target-shim.ts](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/cdp-target-shim.ts)). | WKWebView has no DevTools Protocol. Nothing in the wry docs offers one. |
| Chrome extensions and the Web Store | `electron-chrome-extensions` and `electron-chrome-web-store` ([package.json L56-L57](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/package.json#L56-L57), [load-user-extensions.ts L148](https://github.com/viko-nexus/organon/blob/0233ef133f48b8c8ceec329c5ca24a34cd48b261/app/apps/desktop/src/main/lib/browser/extension-host/load-user-extensions.ts#L148)) | Tauri marks browser extensions "Unsupported" on macOS. |
| A browser pane that renders like Chrome | Chromium inside Electron | WKWebView renders like Safari. Sites that only support Chrome behave differently. |

The owner chose to keep all three, with Chromium inside the app (D-56). The options, CEF among
them, and the recommendation are in [browser-engine.md](browser-engine.md).

## Other things that matter

- **Hard rules 1 to 6 apply to the rebuild.** It calls no Paradev server, shows no Paradev or
  Superset branding, keeps the MIT notice for any code copied from `app/`, stays private, and runs
  beside both the official app and Organon: its own app id, URL protocol, data folder and ports.
- **Memory.** D-06 measured about 450 MB for the official app and about 1,169 MB for one Claude
  process.
  The agents stay the same processes in the rebuild, so most of the memory stays too. With the
  recommended Electron shell, the shell's memory stays as well; what the Rust core saves in the
  backend has not been measured.
- **The UI is the largest part.** "Keep" lines alone are 246,590 in `apps/desktop` and 31,315 in
  the UI packages, 43% of all lines. The rebuild reuses them only if the Electron calls under them
  are replaced by something with the same shape.
- **Where rust-anything fits.** Its whole-app flow covers CLIs, HTTP servers and libraries.
  host-service is an HTTP server, so its behaviour can be recorded from Organon and replayed
  against the Rust version as the proof of "the same". It does not cover the desktop shell or
  WebKit differences.
- **Toolchain on this Mac.** Rust 1.99.1 comes from Homebrew's `rustup`, but `cargo` is not on
  `PATH`; it is at `/opt/homebrew/opt/rustup/bin/cargo`. Rust builds are heavy on the 16 GB Mac:
  build with a job limit (`-j 4`), and do not run a Rust build next to the desktop `tsc`.

## Order of work, if it goes ahead

Each step ends with a short written result before the next starts. This order assumes the
recommended Electron shell.

1. **Shell.** A thin Electron shell in `app-rs/` with its own ids, loading the existing renderer,
   with a Rust core that answers one host-service route. Measure RAM against Organon.
2. **host-service in Rust,** route by route, each checked against recordings of Organon's
   host-service.
3. **Agents:** `chat-runtime` in its own TypeScript process, driven by the Rust core (replaced 2026-12-12 by D-95: ported to the Rust host in phase 20).
4. **The remaining main-process features,** from the safe list first.

## Owner's answers, 2026-11-22 (D-56)

- **Browser pane and extensions:** keep them, with agent control, and with Chromium inside the
  app; CEF is allowed. See [browser-engine.md](browser-engine.md).
- **A Node or Bun process for the Claude SDK:** allowed, or whatever is best without losing a
  feature.
- **Code:** in `app-rs/`, next to `app/`. Docs in `docs/app-rs/`.
- **Name and ids:** keep "Organon"; see [README.md](README.md#historical-name-and-ids-proposal).
