# Running Organon in development

Organon needs no database, Docker or account: the desktop app serves its own API (D-15).

```bash
cd app
bun install                        # Bun version from .bun-version
./.organon/setup.local.sh          # once per checkout: writes .env, picks ports
env -u ELECTRON_RUN_AS_NODE \
  TURBO_TELEMETRY_DISABLED=1 \
  bun run dev:desktop
```

- `env -u ELECTRON_RUN_AS_NODE`: a terminal inside VS Code sets that variable, and Electron then
  starts as plain Node (`electron.app` is undefined).
- `TURBO_TELEMETRY_DISABLED=1`: Turborepo's own telemetry goes to Vercel when it is on in your
  turbo settings.
- The dev app's home is `app/organon-dev-data/` (from `.env`), not `~/.organon`; `.env` values win
  over variables set in the shell.
- The local API listens on the `NEXT_PUBLIC_API_URL` port from `.env`. Two Organon instances need
  two ports.
- For UI checks over the Chrome DevTools Protocol, add `RENDERER_REMOTE_DEBUG_PORT=<port>`.
- The dev app runs the Rust host, its only host (phase 13 R5). Build it first in `app-rs/`
  (`cargo build -p organon-next-host`); the dev app starts `app-rs/target/debug/organon-next-host`.
  For a build elsewhere (another `CARGO_TARGET_DIR`), set
  `ORGANON_DEV_FRONT_DOOR=<path to organon-next-host>` with `--env-mode=loose`. Without the binary
  the dev app shows "Organon could not start its host". A change to the Rust host needs a new
  `cargo build` and a host restart (tray > Host Service > Restart).
