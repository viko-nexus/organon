# Resource guard

Asked for by the owner on 2026-11-22, after the Mac hung: "menurutmu kita bisa buat semacam service
atau backend process yg mengecek ram, cpu dan mengatur agent atau organon agar tetap stabil ketika
ada proses dari agent atau yg lain". The owner chose option (c): notify, put Messages and Mail to
sleep, hold automations, and pause heavy agent processes on their own.

## What happened

At 12:36–12:44 WITA three `tsc` processes outside Organon used 6.0 + 5.9 + 2.0 GB on a 16 GB
Mac. Organon's resource journal (`~/.organon/resources.jsonl`) read memory pressure `critical`
for eight minutes, swap 11.7 of 12 GB and a load average of 424. macOS killed system services for
lack of compressor space and WindowServer timed out. The journal saw all of it and did nothing.

## Goal

Keep the Mac usable when memory runs out, by acting on what Organon owns and telling the owner
about what it does not own.

## Levels

macOS gives a memory pressure level (`kern.memorystatus_vm_pressure_level`: 1 normal, 2 warn,
4 critical). The guard reads it every 5 seconds; the call costs a few milliseconds. It reads the
process list (`ps`) only while the level is not normal.

| Level | What the guard does |
|---|---|
| warn (on entering) | Puts every Messages account in Saver mode that is not on screen to sleep (an account set to Always stays loaded by choice). Holds automations: a run that falls due waits until the hold ends and does not count as missed. Sends one notification naming the heaviest process. |
| critical for 20 s | Pauses (SIGSTOP) the heaviest agent process of at least 1 GB, one at a time, 30 s apart. Notifies. |
| normal for 30 s | Resumes (SIGCONT) every process it paused, ends the automation hold, and says so. |

An **agent process** runs below a direct child of an Organon host service or terminal daemon: a
chat agent's tool run, or a command started from an Organon terminal's shell. The guard never
pauses Organon's own processes (desktop, host service, terminal daemon), their direct children
(chat agents, terminal shells), or any process outside Organon. For a heavy process outside Organon (for example `tsc` from VS Code) it only notifies.

## The owner stays in control

- A banner on the dashboard lists paused processes with **Resume** and **Stop** (SIGTERM).
- A process the owner resumed by hand is not paused again for 10 minutes.
- Settings › General › "Resource guard" turns the whole guard off; turning it off resumes what it
  paused and ends the hold. It is on by default.

## Limits

- Pausing does not free memory a process already holds. It stops the process from growing and
  from competing for CPU, so macOS can compress and swap. Only Stop frees the memory.
- A paused process holds its agent turn: the agent waits until the process resumes.
- macOS reports pressure late on a fast spike. The guard acts within 5 to 25 seconds; a process
  that grows faster than that can still reach critical first.
- Linux and Windows: the guard does nothing (no pressure level is read there yet).
- Mail is not put to sleep: it is a light IMAP client in the main process with no web page to
  unload (option c named it; there is nothing in it to free).

## Parts

| Part | File |
|---|---|
| Rules, pure and tested | `apps/desktop/src/shared/resource-guard/policy.ts` |
| Loop, process list, signals, notifications | `apps/desktop/src/main/lib/resource-guard/` |
| Automation hold | `apps/desktop/src/main/lib/automations/scheduler.ts` |
| Messages sleep | `MessagesController`, through the Messages main-process events |
| Banner and setting | renderer dashboard and Settings › General |
