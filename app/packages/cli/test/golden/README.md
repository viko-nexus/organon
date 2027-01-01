# CLI golden fixtures

The output of the TypeScript `organon` CLI, kept as files. The Rust CLI (phase 30) must print the
same bytes for the same command.

| File | What |
|---|---|
| `schema.json` | `organon schema` |
| `help/<path>.txt` | `organon <path> --help` for every command and group in the schema; `help/organon.txt` is the root |
| `commands/<name>.json` | A read command with `--json` |
| `commands/<name>.txt` | The same command as a person sees it (not for `skills.list`: its table cuts the temp path before it can be normalised) |
| `commands/version.txt`, `completion.*.txt`, `error.*` | `--version`, shell completion, and errors |
| `results.json` | Exit code, stderr and argv of every file above |
| `host.json` | The canned answers of `host.ts` as the fixture host sends them (superjson), which the Rust CLI's tests serve |

The commands and their arguments are in `cases.ts`.

## Run

From `app/packages/cli`:

```bash
bun test test/golden                  # compare with the files
GOLDEN_UPDATE=1 bun test test/golden  # write the files again, and delete the ones no case makes
```

Review the diff after an update: every changed line is a change of the CLI contract.

## How a run works

- `compile.ts` compiles the CLI into one binary, the way the desktop app bundles it. It runs in a
  child process, because `Bun.build` inside `bun test` is much slower, and when the test file loads,
  not in a hook, because on a busy machine it can take longer than the 5 s hook timeout.
- `host.ts` holds canned tRPC answers. One local Bun server serves them: the local API under
  `/api/trpc/` and the host under `/trpc/`. A procedure without an answer returns `NOT_FOUND`, and
  the test fails if any command calls one.
- The binary runs with a throwaway `HOME`, a host manifest in it, a fixed organization, host id and
  API key, `TZ=UTC`, `LANG=C` and `NO_COLOR=1`. No agent variables are set, so `--json` is off
  unless a case passes it.
- The manifest pid is a `sleep` started as `organon-host`, so the CLI trusts the manifest.
- The `HOME` also holds one installed plugin skill (`golden-review`), for `skills list`.

## Normalisation

Only values that differ between runs are replaced:

| Value | Written as |
|---|---|
| The server's random port, in its URL and in `"port": N` | `http://127.0.0.1:45678`, `"port": 45678` |
| The fake host's pid, in `"pid": N` and `pid N` | `4242` |
| The temp dirs: Organon home, `HOME`, the rig dir | `<organon-home>`, `<home>`, `<tmp>` |
| `uptimeSec` in `status --json` | `0` |
| The uptime in `status` text (`up 5 seconds)`) | `up <uptime>)` |

Numbers stay numbers, so the JSON files stay valid JSON. Dates in the canned answers are fixed, so
no timestamp changes between runs.
