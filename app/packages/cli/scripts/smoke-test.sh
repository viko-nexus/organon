#!/usr/bin/env bash
#
# Smoke-tests a built CLI distribution. Single source of truth shared by
# CI (.github/workflows/build-cli.yml) and the local Docker reproduction
# (build-dist-linux-docker.sh) so the two can't drift.
#
# Usage: smoke-test.sh <dist-dir> <target>
#   <dist-dir>  extracted distribution root (contains bin/, lib/, share/)
#   <target>    darwin-arm64 | darwin-x64 | linux-x64 | linux-arm64
#
# The decisive check is "boot the host": the Rust host (bin/organon-host,
# D-130) with the environment `organon start` gives it (lib/host/spawn.ts)
# must migrate both databases and answer health.check. The require() probes
# above it check what its Node children load from the bundle.
set -euo pipefail

DIST="$(cd "${1:?usage: smoke-test.sh <dist-dir> <target>}" && pwd)"
TARGET="${2:?usage: smoke-test.sh <dist-dir> <target>}"
echo "[smoke] dist=$DIST target=$TARGET"

"$DIST/bin/organon" --version
"$DIST/bin/organon" --help | head -5
"$DIST/lib/node" --version
test -x "$DIST/bin/organon-host" || { echo "[smoke] missing the Rust host bin/organon-host" >&2; exit 1; }
test ! -e "$DIST/lib/host-service.js" || { echo "[smoke] host-service.js is still shipped" >&2; exit 1; }
test ! -e "$DIST/lib/pty-daemon.js" || { echo "[smoke] pty-daemon.js is still shipped: the host runs the daemon" >&2; exit 1; }

# Run from /tmp so Node's module resolution doesn't walk up into a host repo's
# node_modules and shadow the bundle.
( cd /tmp && NODE_PATH="$DIST/lib/node_modules" DIST="$DIST" "$DIST/lib/node" -e '
	const { dirname, join } = require("node:path");
	const { existsSync } = require("node:fs");
	const adapter = require.resolve("@agentclientprotocol/claude-agent-acp/package.json");
	if (!adapter.startsWith(process.env.DIST + "/")) {
		throw new Error("Claude ACP adapter resolved outside the distribution: " + adapter);
	}
	const entry = join(dirname(adapter), "dist/index.js");
	if (!existsSync(entry)) throw new Error("Missing Claude ACP adapter entry: " + entry);
	console.log("[smoke] Claude ACP adapter OK");
' )

# Boot the host. RELAY_URL is omitted (no tunnel); a throwaway org, token,
# secret, home and sqlite DB keep it fully isolated. Reaching health.check
# means it migrated host.db.
echo "[smoke] booting host service"
HSDIR="$(mktemp -d)"
mkdir -p "$HSDIR/home"
HSPID=""
cleanup_host() {
	if [[ -n "$HSPID" ]]; then
		kill "$HSPID" 2>/dev/null || true
		wait "$HSPID" 2>/dev/null || true
	fi
	pkill -f "$DIST/bin/organon-host pty-daemon" 2>/dev/null || true
	rm -rf "$HSDIR"
}
trap cleanup_host EXIT

HSORG="00000000-0000-4000-8000-0000000000aa"
HSPORT="$("$DIST/lib/node" -e 'const s=require("net").createServer();s.listen(0,"127.0.0.1",()=>{console.log(s.address().port);s.close()})')"

env ORGANIZATION_ID="$HSORG" \
	AUTH_TOKEN="smoke-test-token" \
	ORGANON_API_URL="http://127.0.0.1:4890" \
	PORT="$HSPORT" HOST_SERVICE_PORT="$HSPORT" \
	HOST_SERVICE_SECRET="smoke-test-secret" \
	HOST_DB_PATH="$HSDIR/host.db" \
	HOME="$HSDIR/home" ORGANON_HOME_DIR="$HSDIR/home/.organon" \
	ORGANON_NEXT_HOST_PORT="$HSPORT" \
	ORGANON_NEXT_NODE="$DIST/lib/node" \
	ORGANON_NEXT_NODE_MODULES="$DIST/lib/node_modules" \
	HOST_MIGRATIONS_FOLDER="$DIST/share/migrations" \
	ORGANON_CHAT_V3_MIGRATIONS="$DIST/lib/chat-migrations" \
		"$DIST/bin/organon-host" serve > "$HSDIR/host.log" 2>&1 &
HSPID=$!

healthy=0
for _ in $(seq 1 120); do
	if curl -fsS -m 2 "http://127.0.0.1:$HSPORT/trpc/health.check" >/dev/null 2>&1; then
		healthy=1
		break
	fi
	kill -0 "$HSPID" 2>/dev/null || break
	sleep 0.5
done

if [[ "$healthy" != 1 ]]; then
	echo "[smoke] FAIL — host service never reached a healthy listening state" >&2
	echo "----- host.log -----" >&2
	cat "$HSDIR/host.log" >&2
	exit 1
fi
echo "[smoke] host service boot OK"

if ! curl -fsS -m 10 -H "Authorization: Bearer smoke-test-secret" \
	"http://127.0.0.1:$HSPORT/chat-v3/trpc/listSessions?input=%7B%7D" >/dev/null; then
	echo "[smoke] FAIL — chat.db did not open" >&2
	echo "----- host.log -----" >&2
	cat "$HSDIR/host.log" >&2
	exit 1
fi
echo "[smoke] chat.db open OK"
echo "[smoke] all checks passed"
