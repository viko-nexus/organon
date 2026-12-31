#!/usr/bin/env bash
# Builds Organon.app for this Mac from the current checkout, with the
# production defaults (local API, no dev .env). Unsigned, for our own use.
#
# Usage (from app/):
#   bun run build:organon             build into apps/desktop/release/
#   bun run build:organon --install   also copy it to /Applications/Organon.app
#
# ORGANON_RELEASE_DIR=<dir> builds into apps/desktop/<dir> instead of release/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DESKTOP="$ROOT/apps/desktop"
OUT_DIR="${ORGANON_RELEASE_DIR:-release}"
INSTALL=false
[ "${1:-}" = "--install" ] && INSTALL=true

if pgrep -f "$DESKTOP/$OUT_DIR/.*Organon.app/Contents/MacOS/Organon" >/dev/null; then
  echo "Organon is running from $DESKTOP/$OUT_DIR. Quit it first." >&2
  exit 1
fi
if $INSTALL; then
  # The terminal daemon outlives the app window. Stop it only when it holds no
  # terminals, since replacing the bundle under it breaks it.
  for pid in $(pgrep -f "/Applications/Organon.app/.*(/pty-daemon\.js|/organon-next-host pty-daemon)" || true); do
    if pgrep -P "$pid" >/dev/null; then
      echo "Organon's terminal daemon ($pid) still holds open terminals. Close them first." >&2
      exit 1
    fi
    kill "$pid"
    for _ in $(seq 25); do kill -0 "$pid" 2>/dev/null || break; sleep 0.2; done
  done
  if pgrep -f "/Applications/Organon.app/Contents/MacOS/Organon" >/dev/null; then
    echo "Organon is running from /Applications. Quit it first." >&2
    exit 1
  fi
fi

unset ELECTRON_RUN_AS_NODE
export ORGANON_IGNORE_DOTENV=1 TURBO_TELEMETRY_DISABLED=1 CSC_IDENTITY_AUTO_DISCOVERY=false

cd "$ROOT"
bun install
cd "$DESKTOP"
rm -rf "${DESKTOP:?}/dist" "${DESKTOP:?}/${OUT_DIR:?}"
NODE_ENV=production bun run compile:app
bunx electron-builder --config electron-builder.ts --dir --publish never \
  "-c.directories.output=$OUT_DIR"

APP="$(find "$DESKTOP/$OUT_DIR" -maxdepth 2 -name Organon.app -type d | head -1)"
[ -n "$APP" ] || { echo "Build finished but Organon.app was not found in $OUT_DIR" >&2; exit 1; }
echo "Built: $APP"

if $INSTALL; then
  rm -rf /Applications/Organon.app
  ditto "$APP" /Applications/Organon.app
  # Keep one copy: a second Organon.app in the build folder shows up in
  # Spotlight and Launchpad next to the installed one.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -u "$APP" 2>/dev/null || true
  rm -rf "${DESKTOP:?}/${OUT_DIR:?}"
  echo "Installed: /Applications/Organon.app"
fi
