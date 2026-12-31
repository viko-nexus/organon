# Phase 5 · Servers: monitoring and alerts

Status: **phase 1 (MVP) built 2026-11-21**, with ring gauges, session sparklines and health
pills added at the owner's request. Phase 2 (containers, alerts) was built 2026-11-21 to 11-22.
Phase 3 (security checks, actions) is not started.

**Current disposition:** monitoring, container health and alerts are built. Security checks
and confirmed maintenance actions remain open under [Phases](#phases).

## Goals (from the owner)

1. Monitor the health and security of several VPSes and their containers.
2. Show it visually and raise alerts.
3. Open a terminal over SSH, using the keys already on this Mac (for example the ones Termius
   uses).
4. Stay light on this Mac.
5. Leak nothing, and need no setup on the servers unless it is truly needed.

## Approach: agentless, over this Mac's own SSH

Nothing is installed on the servers. Organon reads each one over SSH, with the hosts from
`~/.ssh/config` (11 hosts on this Mac) and the keys in ssh-agent. Organon stores no passwords or
keys.

```
Organon (Mac)                                     VPS / container
┌──────────────────────────────────┐              ┌──────────────────────────┐
│ Servers page                     │              │ nothing installed        │
│  • a card per VPS with charts    │  ssh (keys   │ /proc, df, docker ps,    │
│  • containers                    │ ◄─ in agent) │ journal, ss, apt …       │
│  • security score                │  one session │ read-only commands       │
│  • alerts → notification / Mail  │  every 30–60 s                          │
│  • Terminal button (xterm)       │ ───────────► │                          │
│ Electron main: collector         │              │                          │
└──────────────────────────────────┘              └──────────────────────────┘
```

- **Collector:** runs in Electron main
  ([servers-service.ts L35-L57](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/main/lib/servers/servers-service.ts#L35-L57)).
  It sends one read-only shell script per server per
  interval (30–60 s) and gets JSON back.
  - It reuses one SSH connection per server (ControlMaster/ControlPersist), so there is no
    handshake per reading.
  - Readings are stored in SQLite as a ring buffer, downsampled for 24 hours of charts.
- **Health:** CPU, RAM, disk, load and uptime from `/proc` and `df`; containers from
  `docker ps` and `docker stats --no-stream` when Docker is present.
- **Security checks (heuristic, not an audit):**
  - failed SSH logins (journal or `auth.log`) and open ports (`ss -tuln`);
  - pending security updates and `reboot-required`;
  - root login and password login in `sshd_config`;
  - firewall and fail2ban status.
- **Alerts:** threshold rules, delivered as a Mac notification or by Mail. Examples: disk over
  85%, RAM over 90%, sustained CPU, a container down, a spike in failed logins.
- **Terminal:** Organon's existing terminal (xterm and node-pty) runs `ssh <host>`.
  - Termius hosts need exporting to `~/.ssh/config`. Whether Termius can sync there is not
    verified.
- **Maintenance actions:** restart a container, clean old logs (as in the `server-health-check`
  procedure), apply updates. Every action asks for confirmation; the default is read-only.

## Security

- **Network:** no inbound ports and no agent.
- **Host keys:** strict `known_hosts` checking.
- **Commands:** reading runs a fixed allowlist of commands. Actions run only after confirmation,
  as the SSH user; `sudo` is used only when the owner confirms.
- **Credentials:** stay in ssh-agent and the owner's SSH setup, never in Organon.

## Weight

- No extra Chromium process.
- Target: under 50 MB more in Electron main. This is an estimate, not measured.

## What to take from existing projects

Licenses were read from the GitHub API on 2026-11-21.

| Project | License · language | Use |
|---|---|---|
| [Termix](https://github.com/Termix-SSH/Termix) | Apache-2.0 · TypeScript | Closest stack: SSH host manager and tunnels. Code may be reused with its NOTICE. |
| [Beszel](https://github.com/henrygd/beszel) | MIT · Go | Metric set, Docker readings, card UI |
| [Pulse](https://github.com/rcourtman/Pulse) | MIT · Go | Alert threshold model; Proxmox, if ever needed |
| [Nezha](https://github.com/nezhahq/nezha) | WTFPL · Go | Server card layout |
| [Wave](https://github.com/wavetermdev/waveterm) | Apache-2.0 · Go | Terminal connection UX |
| [Netdata](https://github.com/netdata/netdata), [1Panel](https://github.com/1Panel-dev/1Panel) | GPL-3.0 · Go | Ideas only, no copied code. Both are also installed on the server, which goal 5 rules out. |

## Limits

- **Coverage:** agentless means Organon watches only while this Mac is awake. With the laptop
  closed there are no readings and no alerts. Alerts around the clock would need something on
  the server (for example the Beszel agent); that is the "truly needed" exception, and it is
  for the owner to decide.
- **Detail:** no per-second metrics. The security checks are heuristics.

## Phases

- [x] 1. **MVP:** the server list from `~/.ssh/config`, health cards and the Terminal button (built
      2026-11-21: [#61](https://github.com/viko-nexus/organon/pull/61), terminal in the app [#62](https://github.com/viko-nexus/organon/pull/62), adding servers [#63](https://github.com/viko-nexus/organon/pull/63)).
- [x] 2. Containers and alerts ([#66](https://github.com/viko-nexus/organon/pull/66), [#68](https://github.com/viko-nexus/organon/pull/68), [#69](https://github.com/viko-nexus/organon/pull/69), restart counts
      [#78](https://github.com/viko-nexus/organon/pull/78)).
- [ ] 3. Security checks and confirmed maintenance actions.
      Left open 2026-12-31: not started; no PR found.

## Name and settings (agreed 2026-11-21)

- **Name:** the owner chose "Server". The sidebar item and page read **Servers**, plural like
  Messages and Workspaces. "Hosts" is taken by Settings › Hosts (Organon's own machines).
- **Settings › Servers:** everything that is configuration.
  - Turning the feature on or off, showing it in the sidebar, and the reading interval.
  - The server list: add from `~/.ssh/config` or by hand, edit, remove, group by project, avatar.
  - Alert thresholds and where alerts go (notification or Mail).
- **Servers page:** watching and acting only. This is the same split as Settings › Mail and the
  Mail page.

## UI (agreed 2026-11-21)

- **Sidebar:** a "Servers" item appears when the feature is on, like Messages and Mail
  (`showInSidebar`). Its badge counts open alerts. There is no separate layout switch: server
  work and coding run side by side, and a second navigation would cost upkeep and context.
- **Page:** built like Mail and Messages, reusing their strip pattern (`MailAccountStrip`,
  `MessagesServiceStrip`).
  - **Strip:** one avatar per VPS (initials, or an image of the owner's choosing), a status dot
    (green OK, yellow warning, red alert) and an alert badge.
    - **All** at the top opens a grid of every server.
    - **+** at the bottom adds a server from `~/.ssh/config` or by hand.
    - Right-click gives Terminal, Edit and Remove.
    - The strip scrolls, and servers can be grouped by project, like the sidebar folders.
  - **Menu per VPS**, like Mail's folder list: Overview, Containers, Security, Logs, Terminal,
    each with a badge.
  - **Content:** charts and lists, plus actions (Terminal, Restart…, Clean logs…), each confirmed.
- **Load:** only the open VPS reads details (containers, logs). The others take a short summary
  every 30–60 s.

```
Strip      Menu per VPS          Content
┌──────┐  ┌──────────────────┐  ┌───────────────────────────────────────┐
│ [∑]  │  │ vps-prod   ● OK  │  │ Overview                              │
│ All  │  │──────────────────│  │  CPU ▁▃▂▅▃ 23%   RAM 61%   Disk 42%    │
│──────│  │ ▸ Overview       │  │  Load 0.4 · up 41 d                   │
│ (VP) │◄─│ ▸ Containers  1✗ │  │───────────────────────────────────────│
│ ●    │  │ ▸ Security    2▲ │  │ Containers: api ✓  web ✓  worker ✗    │
│ (DB) │  │ ▸ Logs           │  │ Security: 2 updates · 143 failed SSH  │
│ ▲ 1  │  │ ▸ Terminal       │  │───────────────────────────────────────│
│  +   │  └──────────────────┘  │ [Terminal] [Restart…] [Clean logs…]    │
└──────┘                        └───────────────────────────────────────┘
```

## Research: what to take from existing projects (2026-11-21)

These repositories were read through the GitHub API at fixed commits; nothing was run. Three
claims were spot-checked against the source afterwards: Termix's `ssh2` dependency, Pulse's
default thresholds, and Beszel's memory formula. On this Mac, OpenSSH is 10.3p1, the installed
Organon host-service already has `SSH_AUTH_SOCK`, and a `ControlPath` of
`~/.organon/ssh/%C` is about 65 characters, under the macOS socket path limit.

### Connection: the system `ssh`, not the `ssh2` library

- **What the others do:**
  - [Termix](https://github.com/Termix-SSH/Termix/blob/c43f799d72db2253b24568cc581cf95b8a7a18c3/package.json#L90)
    uses the `ssh2` npm library and keeps its own encrypted credential store and host-key pins.
  - [Wave](https://github.com/wavetermdev/waveterm/blob/9f1c9670d407be3b93cf090319a63ef30bf54d0e/pkg/remote/sshclient.go#L757-L839)
    uses Go's ssh library and partly rebuilds `ssh_config` handling.
- **Our choice:** the OpenSSH binary already handles Include, Match, ProxyJump, ProxyCommand,
  IdentityAgent (1Password, Secretive), certificates, FIDO keys, hashed `known_hosts` and
  `StrictHostKeyChecking`. Organon stores no secrets.
- **Readings:** `ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=10
  -o ServerAliveInterval=15 -o ControlMaster=auto -o ControlPath=~/.organon/ssh/%C
  -o ControlPersist=120 <alias> sh -s`, with the script sent on stdin.
  - A host whose key is not known yet fails cleanly, with no prompt. The owner opens its
    terminal once to trust it.
- **Server list:** the `Host` aliases of `~/.ssh/config`, following Include. Each host's real
  settings come from `ssh -G <alias>`.
- **Ideas to keep:**
  - Never trigger keyboard-interactive prompts (for example a Duo push) from background readings.
  - Wave's "stalled" check: a keep-alive with no answer within 10 s
    ([connmonitor.go](https://github.com/wavetermdev/waveterm/blob/9f1c9670d407be3b93cf090319a63ef30bf54d0e/pkg/remote/conncontroller/connmonitor.go#L133-L192)).
  - Caps on each command run: a 30 s timeout, at most 256 KB of output
    ([Termix ctx-ssh-exec.ts](https://github.com/Termix-SSH/Termix/blob/c43f799d72db2253b24568cc581cf95b8a7a18c3/src/backend/plugins/ctx-ssh-exec.ts#L8-L123)).

### Metrics: raw counters on the server, deltas in Organon

The script prints raw counters and the first field of `/proc/uptime` as a steady clock. Organon
keeps the previous reading per host and computes rates over the poll interval. It resets the
baseline when uptime or a counter goes down (a reboot or a wrap).

| Metric | Source and formula | From |
|---|---|---|
| CPU % | `/proc/stat` line 1. Total = user+nice+system+idle+iowait+irq+softirq+steal; busy = total − idle − iowait; Δbusy/Δtotal | [Beszel cpu.go](https://github.com/henrygd/beszel/blob/6702f013f8ceed0c48d95c1988a58b6d970b5022/agent/cpu.go#L130-L154) (MIT), gopsutil (BSD-3) |
| Memory | `/proc/meminfo`: used = MemTotal − MemAvailable; buff/cache = Cached + SReclaimable + Buffers − Shmem; subtractions never below 0 | [Beszel system.go](https://github.com/henrygd/beszel/blob/6702f013f8ceed0c48d95c1988a58b6d970b5022/agent/system.go#L354-L385) |
| Disk | `df -P`: used = (blocks − bfree)·bsize; % = used / (used + bavail·bsize). Only real filesystem types (ext4, xfs, btrfs, zfs …), one mount per device | [Nezha disk.go](https://github.com/nezhahq/agent/blob/93936422dc010aaaf82428c775139b4953b4c9aa/pkg/monitor/disk/disk.go#L25-L129) (WTFPL) |
| Disk I/O | `/proc/diskstats`, with 512-byte sectors; the 32-bit millisecond fields wrap | [Beszel disk.go](https://github.com/henrygd/beszel/blob/6702f013f8ceed0c48d95c1988a58b6d970b5022/agent/disk.go#L728-L863) |
| Network | `/proc/net/dev`, summing per-NIC deltas. Skip `lo`, `docker*`, `br-*`, `veth*`, `tun`, `tailscale` … | [Beszel network.go](https://github.com/henrygd/beszel/blob/6702f013f8ceed0c48d95c1988a58b6d970b5022/agent/network.go#L159-L260), [Nezha nic.go](https://github.com/nezhahq/agent/blob/93936422dc010aaaf82428c775139b4953b4c9aa/pkg/monitor/nic/nic.go#L14-L43) |
| Load, uptime | `/proc/loadavg`, `/proc/uptime` (which is also correct inside LXC) | Beszel |
| Containers | Docker API through the socket (`/containers/json`, `/containers/{id}/stats?one-shot=1`). CPU = Δcontainer usage / Δsystem usage; memory = usage − `inactive_file` (cgroup v2) or − `cache` (v1). The screen must say which CPU basis it uses | [Beszel docker.go](https://github.com/henrygd/beszel/blob/6702f013f8ceed0c48d95c1988a58b6d970b5022/agent/docker.go#L273-L290) |

- Termix's single-pass `awk` sampler and `df` parser are a ready starting point
  ([metrics.ts](https://github.com/Termix-SSH/Termix/blob/c43f799d72db2253b24568cc581cf95b8a7a18c3/packages/plugin-sdk/src/host-scripts/metrics.ts),
  Apache-2.0). Reusing it means keeping a copy of its license and its copyright line.
- Reading Docker needs the SSH user in the `docker` group, which is effectively root. It is
  opt-in per server.

### Alerts: Pulse's model with Netdata's thresholds

- **States:** each alert has a raise value and a clear value (hysteresis).
  - A warning must hold for 5 minutes; a critical alert skips the wait.
  - An alert clears after 5 minutes below its clear value.
  - A server is offline after 3 failed readings in a row, and back after 3 good ones.
  - Source: [Pulse](https://github.com/rcourtman/Pulse/blob/43c7a01e8870fcc1c985b3a25b937b7328fb0825/internal/alerts/default_config.go#L23-L54)
    (MIT).
- **Noise control:**
  - Repeats are spaced by a cooldown, at most 10 notifications per hour per server.
  - Acknowledging an alert stops its repeats; a rise to critical is notified again unless
    acknowledged.
  - A notice goes out when the alert clears.
  - Flapping (5 changes in 5 minutes) mutes the alert for 15 minutes.
  - Quiet hours are off by default.
  - Nezha adds a cooldown that doubles from 15 minutes up to 24 hours.
- **Default thresholds** (Netdata's defaults; Netdata is GPL, so ideas only, no code):

  | Metric | Rule |
  |---|---|
  | CPU, 10-minute average | warning 85, clears 75; critical 95 |
  | RAM | warning 90, critical 98 |
  | Swap (if present) | warning 90, critical 98 |
  | Disk and inodes | warning 90, clears 80; critical 98, or 90 with under 5 GiB free |
  | Load | 15-minute load above 2× the CPU count: shown only, no notification |
  | Notify | an OOM kill in 30 minutes, a failed systemd unit, a container exited or unhealthy, 3 restarts in 5 minutes |

  Sources: [disks.conf](https://github.com/netdata/netdata/blob/f29a21c232f62086382c712e41d5c5f5d62083a1/src/health/health.d/disks.conf#L10-L37),
  [ram.conf](https://github.com/netdata/netdata/blob/f29a21c232f62086382c712e41d5c5f5d62083a1/src/health/health.d/ram.conf#L3-L44),
  [cpu.conf](https://github.com/netdata/netdata/blob/f29a21c232f62086382c712e41d5c5f5d62083a1/src/health/health.d/cpu.conf#L4-L48).

### Security checks (every 6 hours, no sudo by default)

The ideas come from 1Panel (GPL, ideas only).

- **sshd settings:** 1Panel parses `/etc/ssh/sshd_config` and its Include files itself instead of
  running `sshd -T`, and treats a missing setting as `yes`
  ([ssh.go](https://github.com/1Panel-dev/1Panel/blob/0d6a9ad019649d510415a9ac6e9abe5bf3851833/agent/app/service/ssh.go#L287-L311)).
- **Firewall:** found by which command exists.
- **fail2ban:** `fail2ban-client status sshd`.

| Check | Command | Bad | Needs sudo |
|---|---|---|---|
| SSH config | parse `sshd_config` and `sshd_config.d/*` | root login allowed, password auth, empty passwords | no |
| Firewall | `systemctl is-active ufw firewalld nftables` | none active | no |
| Brute-force guard | `systemctl is-active fail2ban crowdsec` | inactive | no |
| Failed logins | `journalctl -u ssh -u sshd --since -24h` | many failures, or a root password login | adm or journal group |
| Updates | `apt list --upgradable` / `dnf check-update --security` | security updates waiting | no |
| Reboot needed | `/var/run/reboot-required` | present | no |
| Exposed ports | `ss -tulnH`, plus Docker published ports | database ports on 0.0.0.0 | no |
| Extra root users | `awk -F: '$3==0' /etc/passwd` | a UID 0 other than root | no |
| Authorized keys | hash of `~/.ssh/authorized_keys` | changed since the last reading | no |
| Failed units, time sync | `systemctl --failed`, `timedatectl` | a failed unit, clock not synced | no |

- Checks that need sudo are optional and shown as "not checked".
- Critical: root login with a password, or no firewall while a database is open on 0.0.0.0.
- The sudo requirements in this table are standard Linux behaviour, not verified per
  distribution.

### Optional hardening on the server (only if the owner wants it)

A dedicated read-only user whose `authorized_keys` line is
`restrict,command="<script>"` limits that key to the reading script. This is not checked here
against the sshd manual, and it is not needed for the MVP.

## Out of scope for now: an office-grade security stack (noted 2026-11-21)

The owner asked whether an office security stack like the one in a shared Instagram post
(EDR, SIEM, SOAR, threat intel, phishing simulation, BAS) is complex. It is: each block is
usually its own product and needs agents or central infrastructure, which goals 4 and 5 rule
out. Servers covers only the small slice that fits:

| Block | Meaning | Needs | In Servers (agentless)? |
|---|---|---|---|
| EDR | A guard on every laptop and server (malware, odd processes) | An agent on every device | No: goal 5 rules out agents |
| SIEM | Central log collection and analysis | A central log pipeline and storage | A small part: failed SSH logins, failed units, open ports (in the plan) |
| SOAR | Automated response (block an IP, isolate a host) | Playbooks and write access | A small version: maintenance actions the owner confirms, never automatic |
| Threat intel | Feeds of bad IPs and domains, new CVEs | A feed subscription | Maybe later: match brute-force IPs against public block lists |
| Phishing simulation | Testing staff with fake phishing mail | A mail server and campaigns | No: outside what Organon does |
| BAS | Simulated attacks to test the defences | Controlled attack tools and permission | No: risky; only on one's own systems, with written permission |

- **If an office-grade setup is ever needed:** run a dedicated product on its own server (for
  example Wazuh, which covers EDR and SIEM). Organon would then only show its alerts on the
  Servers page, through a read-only integration.
- **Not verified:** the tool names here are examples from general knowledge, not checked in this
  session.
- **Phishing simulation and BAS:** only for the owner's own systems with written permission, and
  never inside Organon.

## MVP (phase 1) spec, for review

**In scope:**

- **Setting:** Settings › Servers lets the owner turn the feature on or off, show it in the
  sidebar, and choose the reading interval (30, 60 or 300 s). The default is on demand: readings
  are taken only while the page is open.
- **Server list:** the `Host` entries of `~/.ssh/config`, skipping wildcard patterns (`*`, `?`),
  plus servers added by hand as an alias, host, user and port. Organon stores no keys or
  passwords.
- **Page:** the strip, "All" grid and Overview described above. The Overview shows CPU, RAM,
  disk per mount, load and uptime, read from `/proc` and `df`.
- **Terminal:** opens `ssh <alias>` in an Organon terminal pane.
- **SSH options for readings:**
  - `BatchMode=yes`: key login only; never prompt for a password.
  - `StrictHostKeyChecking=yes`: an unknown or changed host key stops the reading and says so.
  - `ConnectTimeout=10`.
  - A shared connection: `ControlMaster=auto`, `ControlPersist=300`, with `ControlPath` under
    Organon's home.
- **Reading script:** fixed and read-only. It is sent on stdin and returns JSON. No `sudo`.

**Out of scope for the MVP:** containers, alerts, security checks, maintenance actions, history
beyond the current session.

**Acceptance criteria:**

1. With the feature off, no SSH process runs and the sidebar shows no Servers item.
2. The strip lists the `~/.ssh/config` hosts, and each shows OK, unreachable, needs a key, or
   host key changed.
3. The Overview matches `free`, `df -h` and `uptime` run by hand on the same server, within a
   reading interval.
4. A server with no usable key shows "needs a key" and never opens a password prompt.
5. Terminal opens an interactive `ssh <alias>` that works like one typed by hand.
6. Cost while open with 3 servers at 60 s: Electron main under 50 MB more and under 1% CPU on
   average, measured with `footprint` and `ps`.

**Tests:**

- Unit tests: `ssh_config` parsing, the reading script's JSON parser, the status mapping.
- In the dev app over CDP: the page against a local SSH target.
- On a real VPS: compare with `free`, `df -h` and `uptime`, and with the owner's own SSH setup.

## Phase 1 as built (2026-11-21)

- **Settings › Servers:** a switch, off by default, and "Show Servers in the sidebar". Below them,
  the hosts of `~/.ssh/config` and its Include files, each with a show switch. Git hosting
  (github.com, gitlab.com and similar) is left out.
- **Readings:** the system `ssh` with `BatchMode`, `StrictHostKeyChecking=yes`, `ConnectTimeout=10`
  and `ControlMaster` + `ControlPersist=120`. The socket folder is private to the user (0700, owner
  checked) and short enough for macOS: `~/.organon/ssh`, or `/tmp/organon-ssh-<uid>` when that is
  too long.
  - The script is read-only and sent on stdin. CPU comes from two `/proc/stat` samples one second
    apart.
  - Each run has a 30 s timeout and keeps at most 256 KB of output.
  - Readings are taken only while the page is open: every 60 s, and every 15 s for the server
    on screen.
- **Page:**
  - The strip has All plus one avatar per server, with a status dot.
    (Changed 2026-11-22, see "Terminal and badges" below.)
  - The All grid has a card per server: CPU, RAM and fullest-disk ring gauges, a CPU sparkline,
    the OS and the uptime.
  - The detail view has larger gauges (CPU, RAM, swap, 15-minute load per core), CPU, RAM and
    disk sparklines for this session, and disk bars per mount.
  - Status pills: Healthy, Warning, Needs you, Critical. Warning is 90% and critical 98%, as in
    Netdata.
- **Terminal:** "Open terminal" writes a one-line `.command` file (`exec ssh -- '<alias>'`) and
  opens it in the Mac's default terminal app. There, ssh may ask to trust a host key, which
  readings never do. (Replaced 2026-11-22: the terminal now opens inside Organon.)
- **Checked:**
  - Unit tests cover ssh config parsing, reading parsing, failure classes, settings, the service,
    health and history.
  - In the dev app over CDP: the switch, the sidebar item, the hidden hosts, the All grid and the
    detail view, against two real VPSes.
  - A reading of `forecastinn` matched `free -k`, `df -P`, `uptime` and `nproc` run by hand.
  - **Not tested live:** "Open terminal", because it would open a real shell on the owner's
    server.

## Terminal and badges (2026-11-22)

Asked by the owner after phase 1: "terminal terbuka di organon jangan open external terminal",
then "kl terminal di buat di samping gimana? dan bisa di geser lebarnya", and "badges perlu
dicarikan solusi".

- **Terminal inside Organon:** "Open terminal" opens a panel on the right of the server's detail
  view. It runs `ssh -- '<alias>'` in Organon's own terminal (xterm and node-pty, the same
  `CommandTerminal` the app uses for other commands).
  - The alias must pass `isSafeSshAlias` first, so a host name cannot add ssh options or shell
    text.
  - Drag the handle between the panels to change the width: 25% to 70% of the page, 45% at first.
    The width is kept while the page is open.
  - Closing the panel, pressing the button again, or opening another server ends the ssh
    session. When ssh exits, the panel shows "Session ended" and a Reconnect button.
  - The `.command` file and the main-process route that wrote it are removed.
- **Strip labels:** two letters per server, unique on screen. Servers with the same initials get a
  longer form: `doasas`, `doasas4`, `doasas6` and `doasas-deploy` show DO, D4, D6 and DD;
  `chronicle-hermes-pm` and `-pnc` show CPM and CPN. A number is added only as the last resort.
- **Dots explained:** hovering a server in the strip shows its name, its status and why: CPU, RAM
  and the fullest disk when healthy, or the failure ("Could not reach this server.", "No SSH key
  this server accepts…").
- **Sidebar badge:** the Servers item shows how many servers are not healthy (Warning, Needs you
  or Critical). The badge is red when one is critical, else amber. It counts the last readings
  of this session, so it is filled only after the Servers page has been open.
- **Checked:**
  - Unit tests for the strip labels, the tooltip summary and the badge count.
  - In the dev app over CDP, with real clicks and drags: the panel opens on the right, the ssh
    prompt of `forecastinn` appears, a drag widens it to the 70% limit and xterm follows,
    the width is kept after closing and opening again, and closing ends the ssh process.
  - With all ten hosts shown: labels MA, IA, FO, DO, D4, D6, DD, TR, CPM, CPN; badge "3"
    (two unreachable, one without a key); the tooltip of `doasas` reads "doasas · Critical,
    Could not reach this server."
  - No console errors after a reload.

## Adding servers in Organon (2026-11-22)

Asked by the owner: add a server from the Servers page, "seperti nambah email atau chat di
sidebar", and from Settings. Decision [D-49](../product/decisions.md).

- **Servers page:** the strip ends with **+** (Add server) and, at the bottom, a gear that opens
  Settings › Servers, like Mail's account strip. An empty page has an Add server button.
- **Settings › Servers:** Add server, **Open SSH config** (opens `~/.ssh/config` in the default
  text editor, created empty if missing) and **Refresh**. Servers added in Organon are tagged
  "Added in Organon" and have a Remove button with a confirmation.
- **The form:** Name, Address (IP or domain), User, Port (22) and Key (ssh-agent and the default
  keys, or a key pair found in `~/.ssh`). Each field is checked before anything is written: no
  spaces, newlines or leading dash that could add ssh options or config lines, a port from 1 to
  65535, a key that exists in `~/.ssh`, and a name not already in the config. Main checks again.
- **Written to:** `~/.ssh/config.d/organon`, included from the first line of `~/.ssh/config`
  after a one-time backup. The same name then works in any terminal.
- **Install key:** on a server that is "Needs you" (no key accepted, or host key not trusted yet),
  a card offers Install key. It runs `ssh-copy-id [-i <key>.pub] -- '<name>'` in the terminal
  panel; a successful run reads the server again.
- **Load gauge:** the middle of the gauge shows the 15-minute load itself (for example 12.3), not
  a percentage capped at 100%. The ring still fills by load per core, and the tooltip shows the
  1, 5 and 15-minute loads and the CPU count.
- **Checked:**
  - Unit tests: validation, Host block, Include line, removal, `ssh-copy-id` command, and the
    writer against a temporary `~/.ssh` (backup made once, files 0600, key must exist, only
    Organon's own servers removable).
  - Dev app over CDP with real clicks and typing:
    - wrong values show their errors and write nothing;
    - "+" in the strip added `organon-e2e` (192.0.2.10, a documentation address) and the page
      opened on it, unreachable as expected;
    - the file had the right block (0600), `~/.ssh/config` started with the Include line, the
      backup matched the original byte for byte, and `ssh -G organon-e2e` gave the right user,
      port and key;
    - Remove from Settings emptied Organon's file.
  - After the run, `~/.ssh/config` was restored and its SHA-256 matched the original; the
    backup and `config.d` were removed.
  - **Not run live:** Install key (it would try to log in to a real server) and Open SSH config
    (it opens an editor window). Both are covered by unit tests of their commands only.

## Ask AI (2026-11-22)

- **Ask AI** in a server's header opens the new-Session screen with "No project" chosen and the
  prompt filled in: the server's alias, how to reach it (`ssh <alias>`), Organon's last reading
  (OS, CPU, RAM, fullest disk, 1/5/15-minute load per CPU count, uptime) or its failure, and the
  instruction to use read-only commands first and ask before changing anything. Nothing is sent
  until the owner presses send.
- **Checked:** unit tests for the reading line; in the dev app over CDP, Ask AI on `hermes-pm`
  opened the new-Session screen with the prompt filled in and "No project" chosen. The prompt was
  not sent.
- A right-side Session panel on Servers, Mail and Messages was studied and deferred:
  [right-panel-spike.md](../research/right-panel-spike.md).

## Phase 2, part 1: container health (2026-11-22)

- **Reading:** the read-only script now ends with
  `timeout 8 docker ps -a --format '{{.Names}}<tab>{{.Image}}<tab>{{.Status}}'`, run as the SSH
  user, at most 300 lines, and its exit code. Only the name, image and status are read; labels,
  mounts and environment are not. Without Docker the script says so.
- **States:** running, paused, restarting, exited (with its exit code), created, dead, and the
  HEALTHCHECK result (healthy, unhealthy, starting), all from Docker's own status text.
- **Access:** reading Docker needs the SSH user in the `docker` group, or root. Organon never adds
  either. A user without access shows "This SSH user cannot read Docker", with the warning that
  the docker group is root-level access. A daemon that does not answer, or `docker ps` taking
  over 8 s, shows "Docker did not answer".
- **Health:** an unhealthy or restarting container makes the server **Warning**. An exited
  container does not, because it can be a finished job.
- **Screen:** each card has "N of M containers running" and a count of failing ones. The detail
  view lists the containers, failing ones first, 12 at a time with "Show all".
- **Ask AI:** the prompt also gets the container count and the names of failing containers.
- **Checked:**
  - Unit tests: parsing (states, health, exit codes, empty list, no Docker, no permission, daemon
    down, timeout), the server health rule, and the Ask AI line.
  - The real script over SSH on the six servers: Docker readable on five with the configured
    users, absent on one, counts matching `docker ps` run by hand.
  - In the dev app over CDP: card summaries on every server with Docker, the list and Show all
    on a server with 55 containers, no console errors.
- **Not yet:** alerts (notifications) for containers, and nginx/Traefik checks.

## Ask AI beside the server, container search and server size (2026-11-22)

Asked by the owner: "ask ai di halaman server bisakah tampil di sebelah kanan seperti ketika klik
terminal. perlu di carikan solusi juga ketika klik keduanya", "perlu search container name juga",
"bisakah ditampilkan spec server spt total cpu, ram, storage".

- **Ask AI opens on the right**, like the terminal, instead of leaving the page. It runs Claude
  Code (`claude '<prompt>'`) in Organon's terminal, so the chat is the CLI itself. The prompt is
  the same as before (alias, last reading, containers, read-only first) and is sent when the panel
  opens. The button turns into **Close AI**; closing the panel ends that Claude Code process.
  - It starts in its own empty folder, `~/.organon/server-chats` (0700), not in the home folder.
  - The prompt is passed as one shell word: `'` is escaped and newlines become spaces.
- **Both open:** the right side splits top and bottom, terminal above and AI below, with a handle
  to drag between them. Closing one gives the other the full height. The side's width is still
  dragged against the server view.
- **Container search:** a box above the list filters by name or image, in any case, and shows
  every match.
- **Server size:** the header and each card show the CPU count, total RAM and the sum of the real
  disks, for example "8 CPU · 23 GB RAM · 394 GB disk".
- **Checked:**
  - Unit tests: the chat command's quoting, the container filter, the size line.
  - On a real server, the size matched `nproc`, `/proc/meminfo` and `df` run by hand.
  - In the dev app over CDP: terminal and AI open together split top and bottom; the AI panel
    started in its folder (checked with `lsof`); closing it ended the Claude Code process while
    ssh kept running; closing the terminal ended ssh; "redis" filtered the list to 3; no console
    errors.
  - **Not run to the end:** a full AI answer. Claude Code stopped at a trust question that comes
    from the dev app's folder being inside this repo; the panel was closed there, before the
    prompt was sent.

## Phase 2, part 2: alerts and web servers (2026-11-22)

Decision [D-50](../product/decisions.md). In short:

- **Alerts:** background readings every 5 minutes while Servers and "Notify me about server
  problems" are on. Notifications on change only: offline (3 failed readings) and back, a
  container unhealthy/restarting and recovered, a running container stopped, a web server unit
  down and back. One notification per server and reading, at most four lines; clicking it opens
  the server. The background readings also feed the page and the sidebar badge.
- **Web servers:** systemd units nginx, apache2, httpd, caddy, traefik, haproxy, plus proxy
  containers by image. A failed unit makes the server Warning. Shown only when present.
- **Checked:** unit tests (alert rules, monitor, parsing, health); in the dev app the badge
  updated from a background reading with the Servers page closed; the Web servers card on four
  real servers (nginx units, a Traefik container, a proxy container).
- **Not run live:** a real alert notification, because nothing changed on the servers during
  the run. The rules are covered by unit tests.
- **Still open:** TLS certificate expiry checked from the Mac.

## Phase 2, part 3: RAM and disk alerts (2026-11-22)

Asked by the owner: "lanjut alert ambang disk/ram hingga proses deploy".

- **Levels** for RAM and each disk mount, with Netdata's lines: warning from 90%, critical from
  98%. A level clears only below its clear line, 85% for RAM and 80% for a disk, so a value that
  hovers near 90% does not notify again and again.
- **Notifications** join the background alerts: one when a level rises (ok to warning, warning
  to critical, ok to critical), for example "Disk / at 99% (critical)", and one when it is back
  to ok, for example "RAM back to 70%". Falling from critical to warning stays quiet.
- **Baseline:** as for the other alerts, the first reading after Organon starts only records the
  levels. A disk that is already full at start shows on the page and in the badge, without a
  notification.
- **Checked:** unit tests (rise, critical, no repeat, clear lines for RAM and disk); in the dev
  app the background reading still updated the sidebar badge with no errors.
- **Not run live:** a real threshold notification, since no server crossed a line.

