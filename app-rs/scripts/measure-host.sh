#!/bin/bash
# Measures the Rust host beside the running Organon host-service, on the same workspaces.
#
#   app-rs/scripts/measure-host.sh <host-binary> <copy-of-host.db>
#
# Make the copy read-only from Organon's database first, for example:
#   sqlite3 'file:<~/.organon/host/<org>/host.db>?mode=ro' ".backup /tmp/host.db"
# The script never writes to Organon's data or to any workspace: git runs with
# --no-optional-locks and the Rust host opens the copy read-only.
set -u
BIN=$1
DB=$2
PORT=${PORT:-48931}
SECRET=$(openssl rand -hex 16)
NODE_PID=$(pgrep -f 'app.asar/dist/main/host-service.js' | head -1)
fp() { footprint "$1" 2>/dev/null | awk '/phys_footprint:/{v=$2" "$3} /phys_footprint_peak:/{p=$2" "$3} END{print v" | peak "p}'; }
threads() { ps -M -p "$1" | tail -n +2 | wc -l | tr -d ' '; }
sample() { echo "$1 $(date +%T) rust: $(fp "$RUST_PID") || node: $(fp "$NODE_PID") || threads rust: $(threads "$RUST_PID") node: $(threads "$NODE_PID")"; }

HOST_DB_PATH=$DB HOST_SERVICE_SECRET=$SECRET ORGANON_NEXT_HOST_PORT=$PORT ORGANON_NEXT_SWEEP_SECS=30 "$BIN" spike &
RUST_PID=$!
sleep 3
IDS=$(sqlite3 "$DB" "select id from workspaces where archived_at is null")
echo "start rust=$RUST_PID node=$NODE_PID workspaces=$(echo "$IDS" | wc -l | tr -d ' ')"
echo "cpu-start rust: $(ps -o time= -p "$RUST_PID") node: $(ps -o time= -p "$NODE_PID")"
for i in 1 2 3 4 5 6; do sample "idle-$i"; sleep 10; done
for _ in $(seq 1 20); do
  for id in $IDS; do
    curl -s -o /dev/null -H "Authorization: Bearer $SECRET" "http://127.0.0.1:$PORT/workspaces/$id/refs"
    curl -s -o /dev/null -H "Authorization: Bearer $SECRET" "http://127.0.0.1:$PORT/workspaces/$id/status"
  done
done
sample after-load
for i in 1 2 3 4 5 6 7 8 9; do sleep 10; sample "sweep-$i"; done
echo "cpu-end rust: $(ps -o time= -p "$RUST_PID") node: $(ps -o time= -p "$NODE_PID")"
kill "$RUST_PID"
