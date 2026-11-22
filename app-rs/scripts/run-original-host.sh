#!/bin/bash
# Runs the installed Organon's host-service bundle the way Organon runs it, isolated, to record from.
#
#   app-rs/scripts/run-original-host.sh <scratch-dir> [port]
#
# <scratch-dir> must hold data/host.db, a read-only copy of Organon's host database, and a
# file named secret. HOME points into the scratch dir, so the agent hooks the host writes at
# start land there, not in the real ~/.claude, ~/.codex and the rest. The API URL points at a
# closed port, so nothing reaches Organon's local API.
set -eu
S=$(cd "$1" && pwd)
PORT=${2:-48941}
mkdir -p "$S/home"
export NODE_ENV=production ELECTRON_RUN_AS_NODE=1 HOME="$S/home"
export ORGANIZATION_ID=face9a1a-5559-491f-92bf-21e41cc4a5d5 HOST_DB_PATH="$S/data/host.db"
export HOST_MIGRATIONS_FOLDER=/Applications/Organon.app/Contents/Resources/resources/host-migrations
export AUTH_TOKEN=recording ORGANON_API_URL=http://127.0.0.1:9
export ORGANON_HOME_DIR="$HOME/.organon" HOST_MANIFEST_DIR="$HOME/.organon/host" DESKTOP_VITE_PORT=5999
export HOST_SERVICE_PORT=$PORT HOST_SERVICE_SECRET=$(cat "$S/secret")
exec /Applications/Organon.app/Contents/MacOS/Organon \
  /Applications/Organon.app/Contents/Resources/app.asar/dist/main/host-service.js
