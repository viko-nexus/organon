# Phase 3 · Remote access

**Status:** built and installed 2026-11-18 in [#8](https://github.com/viko-nexus/organon/pull/8)
(decision D-19). Open: a Screen Sharing session from a second device. Paths in `app/` are relative
to `app/`.

## Goal

1. From another computer, the owner uses this laptop's Organon as if sitting at it: macOS Screen
   Sharing over a private network, nothing opened to the Internet.
2. The private network is **Cloudflare Mesh** by default. **Tailscale** is the other choice, picked
   in Organon's settings.
3. Organon's settings show whether this Mac is reachable: the network, this Mac's address on it,
   Screen Sharing on or off, and a switch that keeps the Mac awake while it is plugged in.

Not in this phase: a desktop Organon on another machine that connects to this laptop's host
service directly (the old plan, option D). It needs remote-host support in the app and stays a
later option if Screen Sharing is not enough. Phone access stays with Claude Code Remote Control.

## Findings (2026-11-18)

- This laptop moves between networks, so its LAN address changes (now `192.168.1.x`). A tunnel route
  to that address would break; Mesh gives each enrolled device its own address instead
  ([device-to-device guide](https://developers.cloudflare.com/cloudflare-one/setup/replace-vpn/device-to-device)).
- Tailscale is already running here with address `100.111.203.63` and a route for `100.64.0.0/10`.
  Cloudflare Mesh's default device range `100.96.0.0/12` lies inside it, so the Mesh range is moved
  to an RFC 1918 subnet; custom ranges from RFC 1918 or CGNAT space are allowed
  ([reserved IPs](https://developers.cloudflare.com/cloudflare-one/networks/routes/reserved-ips)).
  Proposed: `10.250.0.0/24`, unused by the networks this laptop has seen.
- A Zero Trust organization for `n8n.doasas.cloud` already exists, but it belongs with client
  work, so the owner chose a separate Cloudflare account for this on 2026-11-18: account
  "Organon", team domain `organon.cloudflareaccess.com`. The free plan covers 50 users at $0
  ([plans](https://www.cloudflare.com/plans/sase-zero-trust.md)).
- The laptop sleeps after one minute on power and on battery (`pmset -g custom`), and Screen
  Sharing is off (nothing listens on port 5900).
- Electron's `powerSaveBlocker.start("prevent-app-suspension")` keeps the system awake and lets the
  screen turn off ([Electron docs](https://www.electronjs.org/docs/latest/api/power-save-blocker)),
  so Organon can keep the Mac awake without `sudo pmset`. Whether it also holds with the lid closed
  is to be tested.

## Design

**Network (done by the owner in the Cloudflare dashboard, with written steps):**

- Device IP range `10.250.0.0/24`.
- Device profile in Include mode with only that range, so ordinary traffic does not go through
  Cloudflare and Tailscale keeps working.
- A Gateway network policy that lets only the owner's identity reach this laptop's Mesh address on
  TCP 5900 and blocks other Mesh traffic to it.
- Cloudflare One Client on this laptop and on the other computer, enrolled in the same organization.

**macOS:** Screen Sharing on, allowed for the owner's account only.

**Organon, Settings › Remote access:**

- Network: Cloudflare Mesh (default) or Tailscale, stored in `local.db` settings.
- This Mac's address on the chosen network and whether it is connected: the IPv4 of the network
  interface in `10.250.0.0/24` for Mesh, or `tailscale ip -4` for Tailscale. A copy button gives
  `vnc://<address>`.
- Screen Sharing on or off (port 5900 listening), with a button that opens System Settings › Sharing.
- "Keep this Mac awake while plugged in": a `powerSaveBlocker` held only while on AC power, so the
  battery is not drained.

## Steps

- [ ] 1. Cloudflare and macOS setup with the owner: device range, device profile, Gateway policy,
      clients on both machines, Screen Sharing on. Check with `nc -vz <mesh-ip> 5900` from the other
      computer.
      - Dashboard done 2026-11-18 in account "Organon": team domain `organon`; the Mesh wizard set
        device enrollment to the owner's email only, TCP/UDP/ICMP Gateway proxy, a unique IP per
        device and "Allow all Cloudflare One traffic to reach enrolled devices" (it also created an
        unconnected node `setup-only` and the node-only "Mesh Network Profile"). Added by hand:
        IP subnet `organon-mesh` `10.250.0.0/24`, IP profile `organon-mesh-owner` (owner's email),
        and device profile "Organon owner devices" (owner's email, Traffic and DNS, Split Tunnels
        Include `10.250.0.0/24` only), above the Default profile. TLS decryption stays off. No
        Gateway network policy yet: only the owner's devices can enroll.
      - This laptop, 2026-11-18: Cloudflare One Client 2026.8.2115.0 enrolled in team `organon`
        (`warp-cli status` Connected), Mesh address `10.250.0.1` on `utun9`, profile in Include mode
        with only `10.250.0.0/24`; the default route stays on the LAN and Tailscale's `100.64/10`
        route is untouched. Screen Sharing on (port 5900 listening), allowed for Administrators,
        whose only person is the owner; the macOS firewall is off.
      - A connection from this laptop to its own Mesh address times out: macOS routes it into the
        tunnel (`route -n get 10.250.0.1` gives `utun9`), unlike Tailscale. So the check has to come
        from another device.
      - Still to do: enroll a second device (another computer, or a phone with the Cloudflare One
        Agent app and a VNC viewer) and connect to `vnc://10.250.0.1` from it.
      - Optional, not done: delete the unconnected `setup-only` node; add a Gateway network policy
        that allows only the owner on TCP 5900 to `10.250.0.0/24`.
      - Left open 2026-12-31: no record of a second enrolled device or a `nc` check from it.
- [x] 2. Main process: read the network address and state for both providers, Screen Sharing state,
      and the keep-awake blocker; settings columns and migration. Unit tests. Done 2026-11-18 in
      [89b0c4a](https://github.com/viko-nexus/organon/commit/89b0c4a0a):
      `apps/desktop/src/main/lib/remote-access/`, router `remoteAccess`, migration `0064` (renumbered
      from 0063 on rebase, as main's `0063_add_browser_default_zoom` came first), 5 tests.
- [x] 3. Settings › Remote access page and its translations. Done 2026-11-18 in
      [5a795de](https://github.com/viko-nexus/organon/commit/5a795de78): the
      existing Remote Access page (`/settings/security`) now holds the network choice, Screen Sharing
      and keep-awake instead of the relay switch. Checked in the dev app over CDP: Cloudflare Mesh
      shows "not connected" (no address in `10.250.0.0/24` yet), Tailscale shows `100.111.203.63`,
      the copy button gives `vnc://100.111.203.63`, "Open Sharing settings" opens System Settings,
      and keep-awake reports "on battery" with no power assertion while unplugged. The plugged-in
      case is covered by unit tests and checked in step 4.
- [ ] 4. End-to-end check: the page in the dev app over CDP, a Screen Sharing session from the other
      computer over Mesh, then over Tailscale after switching; `pmset -g assertions` shows the
      keep-awake while plugged in and none on battery.
      - Done 2026-11-18 in the dev app over CDP, with real clicks from Settings › Remote Access:
        Cloudflare Mesh shows "Connected. This Mac is at 10.250.0.1." and the copy button gives
        `vnc://10.250.0.1`; switching to Tailscale shows `100.111.203.63` and copies
        `vnc://100.111.203.63`; switching back shows `10.250.0.1` again. Screen Sharing shows "On".
      - Keep-awake, switched on while plugged in: the page says "Holding this Mac awake now." and
        `pmset -g assertions` lists a `NoIdleSleepAssertion` from the app. Unplugged: the assertion
        is gone and the page says "On battery: this Mac may sleep until it is plugged in." within
        1 s. Plugged in again: the assertion is back and the page follows within 4 s (it polls every
        5 s). The switch was turned off again after the test.
      - Still to do: a Screen Sharing session from a second device, over Mesh and over Tailscale.
      - Left open 2026-12-31: no record of that session. The code is still on main
        ([remote-access/](https://github.com/viko-nexus/organon/blob/744c045feb/app/apps/desktop/src/main/lib/remote-access/index.ts)).
- [x] 5. Docs, build, install, pull request. Done 2026-11-18 in
      [#8](https://github.com/viko-nexus/organon/pull/8): rebased on main (migration renumbered to
      `0064`), `tsc` clean, 5 unit tests pass, Biome clean, `check:i18n` 0 missing; `build:organon`
      installed to `/Applications/Organon.app`, whose `~/.organon/local.db` now has 65 migrations
      and the `remote_access_provider` and `keep_awake_on_power` columns.
