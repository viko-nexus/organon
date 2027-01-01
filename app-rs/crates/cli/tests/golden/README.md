# CLI golden fixtures

The output of the TypeScript `organon` CLI, recorded in step 30-2
([#723](https://github.com/viko-nexus/organon/pull/723)) and kept as files after the TS CLI was
removed in step 30-11. The Rust CLI must print the same bytes for the same command. They are the
CLI contract that agents and skills parse.

**Frozen.** No tool writes these files any more, `host.json` included. Edit them by hand, only on
purpose, and review the diff: every changed line is a change of the contract.

| File | What |
|---|---|
| `schema.json` | `organon schema` |
| `help/<path>.txt` | `organon <path> --help` for every command and group in the schema; `help/organon.txt` is the root |
| `commands/<name>.json` | A read command with `--json` |
| `commands/<name>.txt` | The same command as a person sees it (not for `skills.list`: its table cuts the temp path before it can be normalised) |
| `commands/version.txt`, `completion.*.txt`, `error.*` | `--version`, shell completion, and errors |
| `results.json` | Exit code, stderr and argv of every file above |
| `host.json` | The canned answers of the fixture host (superjson), which the tests serve |

## Run

From `app-rs/`:

```bash
cargo test -p organon-cli
```

## How a run works

- One local server serves `host.json`: the local API under `/api/trpc/` and the host under
  `/trpc/`. A procedure without an answer returns `NOT_FOUND`.
- The binary runs with a throwaway `HOME`, a host manifest in it, a fixed organization, host id and
  API key, `TZ=UTC`, `LANG=C` and `NO_COLOR=1`. No agent variables are set, so `--json` is off
  unless a case passes it.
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
