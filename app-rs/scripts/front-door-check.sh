#!/bin/bash
# One look at the Rust front door in the installed Organon, for the Milestone A trial
# (docs/app-rs/milestone-a.md). Reads only: the manifest, /next/stats, the logs, ps.
#
#   app-rs/scripts/front-door-check.sh [since, in UTC, e.g. 2026-11-24T03:32]
#
# The token in the manifest is used for /next/stats and never printed.
set -uo pipefail
SINCE=${1:-}
python3 - "$SINCE" <<'EOF'
import glob, json, os, re, subprocess, sys, urllib.request
from datetime import datetime, timedelta, timezone

since = sys.argv[1]
home = os.path.expanduser("~/.organon")
manifests = glob.glob(os.path.join(home, "host", "*", "manifest.json"))
if not manifests:
    sys.exit("no host manifest: is Organon running?")
manifest = json.load(open(manifests[0]))
folder = os.path.dirname(manifests[0])

def rss_mb(pid):
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return int(out) // 1024 if out else None

doors = subprocess.run(["pgrep", "-f", "resources/bin/organon-next-host serve"], capture_output=True, text=True).stdout.split()
print(f"manifest   endpoint {manifest['endpoint']}  host-service pid {manifest['pid']} ({rss_mb(manifest['pid'])} MB)")
print(f"front door {'pid ' + ', '.join(doors) + ' (' + str(rss_mb(doors[0])) + ' MB)' if doors else 'NOT RUNNING'}")

try:
    request = urllib.request.Request(manifest["endpoint"] + "/next/stats",
                                     headers={"Authorization": "Bearer " + manifest["authToken"]})
    stats = json.loads(urllib.request.urlopen(request, timeout=10).read())
    total = stats["rustCalls"] + stats["originalCalls"]
    print(f"stats      {stats['rustCalls']} in Rust, {stats['originalCalls']} forwarded, "
          f"fallback {stats['fallbackRate']:.1%} of {total} since the front door started")
except Exception as error:
    print(f"stats      unavailable: {error} (front door off, or host-service alone)")

log = os.path.join(folder, "front-door.log")
if os.path.exists(log):
    lines = open(log, errors="replace").read().splitlines()
    odd = [l for l in lines if "listening on" not in l]
    print(f"front-door.log  {len(lines)} lines, {len(odd)} other than start lines")
    for line in odd[-10:]:
        print("   ", line[:200])

main_log = os.path.expanduser("~/Library/Logs/Organon/main.log")
if os.path.exists(main_log):
    # main.log is in local time; `since` is UTC, as resources.jsonl is.
    local_since = (datetime.fromisoformat(since).replace(tzinfo=timezone.utc).astimezone()
                   .strftime("%Y-%m-%d %H:%M") if since else "")
    events = [l for l in open(main_log, errors="replace")
              if "front door" in l and l[1:17] >= local_since]
    print(f"main.log   {len(events)} front door lines" + (f" since {since}" if since else ""))
    for line in events[-8:]:
        print("   ", line.strip()[:200])

journal = os.path.join(home, "resources.jsonl")
if os.path.exists(journal):
    start = datetime.fromisoformat(since).replace(tzinfo=timezone.utc) if since else datetime.now(timezone.utc) - timedelta(days=1)
    previous, gaps, heaps = None, [], []
    for line in open(journal):
        try:
            row = json.loads(line)
        except ValueError:
            continue
        at = datetime.fromisoformat(row["at"].replace("Z", "+00:00"))
        if at < start:
            continue
        main = (row.get("desktop") or {}).get("main") or {}
        heaps.append((main.get("heapMb") or {}).get("used") or 0)
        if previous and (at - previous).total_seconds() > 150:
            gaps.append((previous, at))
        previous = at
    print(f"resources  {len(heaps)} samples since {start:%Y-%m-%d %H:%M}Z, main heap max {max(heaps, default=0)} MB, "
          f"{len(gaps)} gaps over 150 s (a freeze, or the Mac asleep)")
    for a, b in gaps[-5:]:
        print(f"    {a:%m-%d %H:%M}Z -> {b:%H:%M}Z ({(b - a).total_seconds() / 60:.1f} min)")
EOF
