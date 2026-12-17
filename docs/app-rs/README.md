# app-rs docs

Docs for the [Organon Rust host](../../app-rs/README.md). It replaces host-service in place
([phase 13](../plan/phase-13-rust-host-cleanup.md)); the [agent runtime migration](../plan/phase-20-rust-agent-runtime.md)
moved chat reads first; agent processes run in Rust for the agents named in `~/.organon/rust-chat-on` (Claude and 9Router since 2026-12-16, OpenCode since 2026-12-17). Electron and React stay in `app/`.

| Doc | What it holds |
|---|---|
| [analysis.md](analysis.md) | What the code is made of, measured with rust-anything, and which features are safe in Rust, need a spike, or have no equivalent in WebKit. |
| [host-port-plan.md](host-port-plan.md) | How host-service moves to Rust behind a front door, wave by wave, each wave checked against the original. Current progress is in [phase 13](../plan/phase-13-rust-host-cleanup.md) and the [coverage map](../../app-rs/MAP.md). |
| [milestone-a.md](milestone-a.md) | Organon running on the Rust front door: the risks closed before going live, the launcher, and a three-day trial. |
| [spike-host-service.md](spike-host-service.md) | The first spike: workspaces, refs, watchers and events in Rust, measured beside Organon's host-service (about 4.4 MB against 195 to 267 MB, for a slice of the work). |
| [browser-engine.md](browser-engine.md) | How Chromium stays inside the app with the browser pane, agent control and extensions: Tauri, CEF and Electron compared. Recommends a thin Electron shell with a Rust core. |

Decisions: [D-55](../product/decisions.md#d-55--2026-11-22--a-rust--typescript-rebuild-may-be-built-beside-organon),
[D-56](../product/decisions.md#d-56--2026-11-22--the-rebuild-keeps-chromium-in-the-app-and-lives-in-app-rs)
[D-57](../product/decisions.md#d-57--2026-11-22--organon-next-is-an-electron-shell-with-a-rust-core)
and [D-58](../product/decisions.md#d-58--2026-11-22--host-service-moves-to-rust-behind-a-front-door).

## Historical name and ids proposal

[D-78](../product/decisions.md) superseded the separate-app rollout below. The installed app
keeps the Organon name and data directory; `organon-next-host` is its bundled host binary.

Decided by the owner on 2026-11-22 (D-57): "Organon Next".

The owner wants to keep "Organon". The rebuild is the next version of the same app, not a new
product, so in the end it should carry the name and ids alone. Until then it has to run beside
Organon (hard rule 6 applies to it as well), so the two cannot share ids.

**While both run, the rebuild is "Organon Next".** This follows the Canary build that already
exists: "Organon Canary" with `com.vikonexus.organon.canary`
([electron-builder.canary.ts L20-L28](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/electron-builder.canary.ts#L20-L28)).

| | Organon today | Organon Next |
|---|---|---|
| Name | Organon | Organon Next |
| App id | `com.vikonexus.organon` ([electron-builder.ts L52](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/electron-builder.ts#L52)) | `com.vikonexus.organon.next` |
| URL protocol | `organon` ([electron-builder.ts L178](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/electron-builder.ts#L178)) | `organon-next` |
| Home folder | `~/.organon` ([paths.ts L5](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/packages/agent-setup/src/paths.ts#L5)) | `~/.organon-next` |
| Local API | `127.0.0.1:4890` ([env.main.ts L21](https://github.com/viko-nexus/organon/blob/973612f2d884aa500b713ff49446387b3888aa56/app/apps/desktop/src/main/env.main.ts#L21)) | Another port, picked in the first step |

**When the rebuild matches Organon and the owner says yes,** it takes the plain name and ids:
"Organon", `com.vikonexus.organon`, `organon://` and `~/.organon`. The TypeScript build is retired
then. The rebuild imports Organon's data into its own format once, and keeps a backup of the old
folder. macOS ties permissions such as Accessibility and Screen Recording, and Keychain entries, to
the app's id and signature, so expect to grant some of them again at that switch (not checked).

The code folder stays `app-rs/` either way: it names what is in it, not what the user sees.
