#!/bin/bash
# Records every wave from the isolated original host-service, then replays it against the
# original and against the front door. A wave with cases/<wave>.effects.json runs with
# --effects: each call starts from the same state and what it changed is compared too.
#
#   app-rs/scripts/replay-waves.sh <scratch-dir>
#
# BIN picks the host binary (default target/debug/organon-next-host), WAVES the waves
# (default: every cases/*.calls.jsonl), KEEP=1 leaves both hosts running. Nothing outside
# <scratch-dir> is written except cases/*.cases.jsonl, which git ignores.
set -uo pipefail
S=$(mkdir -p "$1" && cd "$1" && pwd -P)
R=$(cd "$(dirname "$0")/.." && pwd)
BIN=${BIN:-$R/target/debug/organon-next-host}
for port in 48941 48942 48943; do
  # A host left from an earlier run would answer for the new one, on a deleted database.
  if lsof -ti tcp:$port -sTCP:LISTEN > /dev/null; then
    echo "port $port is in use: stop the host listening there first"; exit 1
  fi
done
"$R/scripts/prepare-recording.sh" "$S" > "$S/recording.env" || exit 1
source "$S/recording.env"
export ORGANIZATION_ID=face9a1a-5559-491f-92bf-21e41cc4a5d5 ORGANON_NEXT_UPSTREAM=http://127.0.0.1:48941
# Both hosts call a fake GitHub API (Octokit's address is test-only configurable) with the
# fixture token, which comes before any stored credential.
python3 -I "$R/scripts/fake-github-api.py" 48943 "$R/cases/github-api.json" > "$S/fake-github.log" 2>&1 &
FAKE=$!
export ORGANON_GITHUB_API_URL=http://127.0.0.1:48943 GH_TOKEN=fixture-token
# Both hosts write git's askpass scripts to the temporary folder: keep them in the scratch one.
mkdir -p "$S/tmp"; export TMPDIR=$S/tmp
# A project's first commit runs git with each host's own environment, not the login shell's:
# the same dates make it the same commit on both.
export GIT_AUTHOR_DATE=$FIXED_GIT_DATE GIT_COMMITTER_DATE=$FIXED_GIT_DATE
"$R/scripts/run-original-host.sh" "$S" 48941 > "$S/original.log" 2>&1 &
ORIGINAL=$!
# The same home and app folders as the original (run-original-host.sh). Both hosts' git takes
# the fixed commit dates from the login shell, which reads the scratch home's .zshenv or
# .bash_profile (prepare-recording.sh).
HOME=$S/home ORGANON_HOME_DIR=$S/home/.organon HOST_MANIFEST_DIR=$S/home/.organon/host \
  ORGANON_NEXT_HOST_PORT=48942 DESKTOP_VITE_PORT=5999 "$BIN" serve > "$S/front-door.log" 2>&1 &
DOOR=$!
# The original starts a pty daemon that outlives it; this one's socket is in the scratch folder.
[ -n "${KEEP:-}" ] || trap 'kill $ORIGINAL $DOOR $FAKE 2> /dev/null; wait $ORIGINAL 2> /dev/null; pkill -f "pty-daemon.js --socket=$S/tmp/"' EXIT
for _ in $(seq 1 120); do curl -s -o /dev/null http://127.0.0.1:48941/ && break; sleep 0.5; done
for _ in $(seq 1 60); do curl -s -o /dev/null http://127.0.0.1:48942/ && break; sleep 0.5; done
if ! kill -0 $ORIGINAL 2> /dev/null || ! kill -0 $DOOR 2> /dev/null; then
  echo "a host did not start: see $S/original.log and $S/front-door.log"; exit 1
fi
# Once started, the original links Claude's agent memory into every worktree workspace whose
# project folder exists (shareClaudeContextForWorktrees). A fixture it reaches while a wave
# records changes under the recording, so wait until it has reached those in the scratch folder.
unlinked() {
  sqlite3 -separator ' ' "$HOST_DB_PATH" "select w.worktree_path, p.repo_path from workspaces w
    join projects p on p.id = w.project_id where w.type = 'worktree' and w.worktree_path like '$S/%'" |
    while read -r wt repo; do
      [ -d "$wt" ] && [ -d "$repo" ] && [ "$wt" != "$repo" ] && [ ! -L "$wt/.claude/agent-memory-local" ] && echo "$wt"
    done
}
for _ in $(seq 1 120); do [ -z "$(unlinked)" ] && break; sleep 0.5; done
[ -z "$(unlinked)" ] || echo "the original has not linked agent memory into: $(unlinked | tr '\n' ' ')"
cd "$R"
failed=0
for w in ${WAVES:-$(ls cases/*.calls.jsonl | sed 's|cases/||; s|\.calls\.jsonl||')}; do
  fx=(); [ -f "cases/$w.effects.json" ] && fx=(--effects "cases/$w.effects.json")
  if ! "$BIN" record --calls "cases/$w.calls.jsonl" --out "cases/$w.cases.jsonl" ${fx[@]+"${fx[@]}"} > "$S/$w.record.log" 2>&1; then
    echo "$w | record failed: $(tail -1 "$S/$w.record.log")"; failed=1; continue
  fi
  for side in original:48941 front-door:48942; do
    ORGANON_NEXT_TARGET=http://127.0.0.1:${side#*:} "$BIN" replay --cases "cases/$w.cases.jsonl" \
      --normalize cases/normalize.json ${fx[@]+"${fx[@]}"} > "$S/$w.${side%:*}.log" 2>&1 || failed=1
  done
  echo "$w | original: $(grep '"matched"' "$S/$w.original.log") | front door: $(grep '"matched"' "$S/$w.front-door.log")"
done
curl -s -H "authorization: Bearer $HOST_SERVICE_SECRET" http://127.0.0.1:48942/next/stats; echo
exit $failed
