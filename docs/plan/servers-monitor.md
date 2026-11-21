# Servers: monitor and maintain VPSes and containers (proposal)

Status: **proposed 2026-11-21, not started.** It needs the owner's review of this proposal before
any code is written.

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
│ host-service: collector + SQLite │              │                          │
└──────────────────────────────────┘              └──────────────────────────┘
```

- **Collector:** runs in host-service. It sends one read-only shell script per server per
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
- Target: under 50 MB more in host-service. This is an estimate, not measured.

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

1. **MVP:** the server list from `~/.ssh/config`, health cards and the Terminal button.
2. Containers and alerts.
3. Security checks and confirmed maintenance actions.

## Open questions

- **Where it lives in the UI:** a sidebar item shown when the feature is on, or a separate layout.
  See the discussion of 2026-11-21.
