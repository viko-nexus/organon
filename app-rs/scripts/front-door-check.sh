#!/bin/bash
# One look at the Rust front door in the installed Organon, for the Milestone A trial
# (docs/app-rs/milestone-a.md). Reads only: the manifest, /next/stats, the logs, ps, and the
# same read calls sent to the front door (Rust) and to host-service (TypeScript) for a side-by-side
# table. Those calls read settings, the workspace list, git status and a folder listing; none writes.
#
#   app-rs/scripts/front-door-check.sh [since, in UTC, e.g. 2026-11-24T03:32]
#
# The token in the manifest is used for the calls and never printed.
set -uo pipefail
SINCE=${1:-}
python3 - "$SINCE" <<'EOF'
import glob, json, os, re, statistics, subprocess, sys, time, urllib.request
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

stats = None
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

# Rust against TypeScript. Memory and CPU are not like for like until Rust answers everything:
# host-service still serves the forwarded calls and runs other work. The fair line is the time
# for the same call, sent as the desktop sends it (a POST batch), to each side.
def ps_fields(pid):
    out = subprocess.run(["ps", "-o", "rss=,time=", "-p", str(pid)], capture_output=True, text=True).stdout.split()
    return (int(out[0]) // 1024, out[1]) if len(out) == 2 else (None, None)

internal = None
if os.path.exists(main_log):
    for line in open(main_log, errors="replace"):
        found = re.search(r"front door; host-service on (\d+)", line)
        if found:
            internal = f"http://127.0.0.1:{found.group(1)}"
if doors and internal:
    token = manifest["authToken"]
    no_input = {"json": None, "meta": {"values": ["undefined"], "v": 1}}

    def batch(base, proc, payload):
        request = urllib.request.Request(
            f"{base}/trpc/{proc}?batch=1", data=json.dumps({"0": payload}).encode(), method="POST",
            headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
        started = time.perf_counter()
        body = urllib.request.urlopen(request, timeout=30).read()
        return (time.perf_counter() - started) * 1000, body

    calls = [("settings.chatRetention.get", no_input), ("workspace.list", no_input)]
    try:
        listed = json.loads(batch(manifest["endpoint"], "workspace.list", no_input)[1])[0]["result"]["data"]["json"]
        local = next(w for w in listed if w.get("type") == "local" and w.get("worktreeExists"))
        calls.append(("workspace.gitStatus", {"json": {"id": local["id"]}}))
        calls.append(("filesystem.listDirectory",
                      {"json": {"workspaceId": local["id"], "absolutePath": local["worktreePath"]}}))
    except Exception:
        pass
    rust_rss, rust_cpu = ps_fields(doors[0])
    ts_rss, ts_cpu = ps_fields(manifest["pid"])
    ts_peak = None
    if os.path.exists(journal):
        for line in open(journal):
            try:
                row = json.loads(line)
            except ValueError:
                continue
            if datetime.fromisoformat(row["at"].replace("Z", "+00:00")) < start:
                continue
            for host in row.get("hostServices") or []:
                if host.get("pid") == manifest["pid"]:
                    ts_peak = max(ts_peak or 0, host.get("memoryMb") or 0)
    print("rust vs typescript   (the same calls, POST batch as the desktop sends, 40 each, median / p95)")
    print(f"    {'':28s} {'Rust':>18s} {'TypeScript':>18s}")
    peak = f" (peak {ts_peak})" if ts_peak else ""
    print(f"    {'memory now, MB':28s} {str(rust_rss):>18s} {str(ts_rss) + peak:>18s}")
    print(f"    {'CPU time since start':28s} {str(rust_cpu):>18s} {str(ts_cpu):>18s}")
    if stats:
        print(f"    {'calls answered':28s} {stats['rustCalls']:>18} {stats['originalCalls']:>18}")
    for proc, payload in calls:
        row = []
        for base in (manifest["endpoint"], internal):
            try:
                for _ in range(3):
                    batch(base, proc, payload)
                times = sorted(batch(base, proc, payload)[0] for _ in range(40))
                row.append(f"{statistics.median(times):.2f} / {times[37]:.2f} ms")
            except Exception as error:
                row.append(f"failed: {type(error).__name__}")
        print(f"    {proc:28s} {row[0]:>18s} {row[1]:>18s}")
EOF
