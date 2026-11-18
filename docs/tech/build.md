# Building and installing Organon

Organon is built from this checkout on the Mac that runs it. The build is unsigned (ad-hoc), for
our own use only.

```bash
cd app
bun run build:organon             # builds apps/desktop/release/mac-arm64/Organon.app
bun run build:organon --install   # also copies it to /Applications/Organon.app
```

- The script ([app/scripts/build-organon.sh](../../app/scripts/build-organon.sh)) runs
  `bun install`, `compile:app` and `electron-builder --dir`, with production defaults: the dev
  `.env` is ignored (`ORGANON_IGNORE_DOTENV=1`), so the app serves its API on
  `http://127.0.0.1:4890` and keeps its data in `~/.organon`.
- It stops if Organon is running from the folder it is about to replace. Quit Organon first.
  Organon's terminal daemon keeps running after the window closes; `--install` stops it when it
  holds no terminals, and stops the build when it still does.
- With `--install`, the copy in the build folder is removed afterwards, so Spotlight and Launchpad
  show one Organon only.
- `ORGANON_RELEASE_DIR=release-next bun run build:organon` builds into
  `apps/desktop/release-next/` instead, which lets a new build finish while the old one runs.
- Your projects, workspaces and settings live in `~/.organon` and survive a rebuild. On first start
  after a build, new local database migrations run by themselves.
