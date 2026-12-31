# Organon Monorepo

Organon is a desktop app that runs coding agents side by side, each in its own git worktree. This is its Turborepo monorepo: the Electron app is `apps/desktop` and shared code is in `packages/`. The host behind the desktop is the Rust host in `../app-rs` (see the root `AGENTS.md`).

You're working inside an Organon workspace, an isolated checkout of this repo: a git worktree on
this machine. "Workspace" in a user message means that, not an editor workspace.

## Project Structure

All projects in this repo should be structured like this:

```
app/
├── page.tsx
├── dashboard/
│   ├── page.tsx
│   ├── components/
│   │   └── MetricsChart/
│   │       ├── MetricsChart.tsx
│   │       ├── MetricsChart.test.tsx      # Tests co-located
│   │       ├── index.ts
│   │       └── constants.ts
│   ├── hooks/                             # Hooks used only in dashboard
│   │   └── useMetrics/
│   │       ├── useMetrics.ts
│   │       ├── useMetrics.test.ts
│   │       └── index.ts
│   ├── utils/                             # Utils used only in dashboard
│   │   └── formatData/
│   │       ├── formatData.ts
│   │       ├── formatData.test.ts
│   │       └── index.ts
│   ├── stores/                            # Stores used only in dashboard
│   │   └── dashboardStore/
│   │       ├── dashboardStore.ts
│   │       └── index.ts
│   └── providers/                         # Providers for dashboard context
│       └── DashboardProvider/
│           ├── DashboardProvider.tsx
│           └── index.ts
└── components/
    ├── Sidebar/
    │   ├── Sidebar.tsx
    │   ├── Sidebar.test.tsx               # Tests co-located
    │   ├── index.ts
    │   ├── components/                    # Used 2+ times IN Sidebar
    │   │   └── SidebarButton/             # Shared by SidebarNav + SidebarFooter
    │   │       ├── SidebarButton.tsx
    │   │       ├── SidebarButton.test.tsx
    │   │       └── index.ts
    │   ├── SidebarNav/
    │   │   ├── SidebarNav.tsx
    │   │   └── index.ts
    │   └── SidebarFooter/
    │       ├── SidebarFooter.tsx
    │       └── index.ts
    └── HeroSection/
        ├── HeroSection.tsx
        ├── HeroSection.test.tsx           # Tests co-located
        ├── index.ts
        └── components/                    # Used ONLY by HeroSection
            └── HeroCanvas/
                ├── HeroCanvas.tsx
                ├── HeroCanvas.test.tsx
                ├── HeroCanvas.stories.tsx
                ├── index.ts
                └── config.ts

components/                                # Used in 2+ pages (last resort)
└── Header/
```

1. **One folder per component**: `ComponentName/ComponentName.tsx` + `index.ts` for barrel export
2. **Co-locate by usage**: If used once, nest under parent's `components/`. If used 2+ times, promote to **highest shared parent's** `components/` (or `components/` as last resort)
3. **One component per file**: No multi-component files
4. **Co-locate dependencies**: Utils, hooks, constants, config, tests, stories live next to the file using them

### Exception: shadcn/ui Components

The `src/components/ui/` and `src/components/ai-elements` directories contain shadcn/ui components. These use **kebab-case single files** (e.g., `button.tsx`, `base-node.tsx`) instead of the folder structure above. This is intentional—shadcn CLI expects this format for updates via `bunx shadcn@latest add`.

## Plugins

The bundled `organon` plugin lives in `plugins/organon/`: a `plugin.json` manifest, `skills/` and
`commands/`. The desktop build copies it into the app, and the desktop provisions its skills at
boot. Details: `docs/plugins.md`.

## Orchestrating agents and workspaces

When work wants a fresh isolated environment, a parallel agent, or a long-running job, reach for the
`organon` CLI instead of hand-rolling git worktrees or doing it all serially in this one. It's
already on `PATH` in Organon terminals, and we dogfood it. `organon` is an alias for the same
binary; write `organon` in code and docs here.

Replace the capitalized placeholders before running these:

```bash
organon ws create --local --project PROJECT_ID --name NAME --branch BRANCH --agent claude --prompt "..."
organon agents create --local --workspace WORKSPACE_ID --agent claude --prompt "..."
organon ws list --local
organon terminals read --local --workspace WORKSPACE_ID --terminal TERMINAL_ID
organon ws archive --local WORKSPACE_ID
```

In order: an isolated workspace with an agent already working in it, another agent in an existing
workspace, what's running, what an agent is doing right now, and cleanup when you're done.

Those agents run in terminals. A user who asks for a new *session* or a *chat* means a chat agent
session, which is a different namespace: use `organon sessions`, not `agents create` or
`terminals`. `terminals read` cannot read a chat session; prompt one with `sessions send`.

```bash
organon sessions create --local --workspace WORKSPACE_ID --agent claude --prompt "..."
organon sessions list --local --workspace WORKSPACE_ID
organon sessions read --local --workspace WORKSPACE_ID --session SESSION_ID
organon sessions send --local --workspace WORKSPACE_ID --session SESSION_ID --prompt "..."
organon sessions close --local --workspace WORKSPACE_ID --session SESSION_ID
```

`resume`, `open`, and `import`, and which agents chat supports: `docs/agent-tooling.md`.

Spawning several related workspaces? Add `--tag SOME_TAG` (repeatable) to `ws create` — tagged
workspaces group into a sidebar folder of that name automatically, so a batch files itself instead
of scattering across the project. `ws list --local --tag SOME_TAG` filters to them, and
`ws update WORKSPACE_ID --tag ...` retags (`--clear-tags` ungroups). Automation-created workspaces
are tagged `automation` by default and collect in an "automation" folder.

`organon schema` prints every command, option and argument as JSON; read it with `jq` to learn the
rest (tasks, automations, hosts, settings) instead of parsing `--help` text. To check only that a
command exists, the exit code of `organon <command> --help` is enough. Details and the version
caveat: `docs/agent-tooling.md`.

```bash
organon schema | jq '.commands[] | select(.path==["terminals"]) | .commands[] | {path, options: [.options[].name]}'
```

Pass `--json` for parsable output; it's on by default under agent environments.

## Internationalization

User-facing strings use Lingui macros with the English text as the message id —
`<Trans>Text</Trans>` or `useLingui()`'s `t({ message })` in React, `i18n._(msg({ message }))`
outside React (Electron main). Identical English with different meanings gets a `context`
so it translates separately. Numbers, currencies, and dates go through
`@organon/i18n/format` helpers, never `new Intl.*("en-US")` or `toLocale*` with a hardcoded
locale. After adding or changing strings, run `bun run check:i18n` (CI enforces it): it
regenerates the catalogs and lists every untranslated message per locale. Write those
translations yourself into each `locales/<locale>/messages.po` and commit the catalogs with
the change — nothing on CI fills translations for you. Conventions: `packages/i18n/README.md`;
terms that never translate: `packages/i18n/glossary.md`.
Directories listed in `packages/i18n/test/enforced-dirs.ts` must not contain hardcoded
JSX text — add a directory there once it is fully converted. `errorMessage()` output is potentially
translated and is display-only: logs, Sentry/PostHog, and error classification use
`rawErrorMessage()` or the error object (enforced by `packages/i18n/test/display-only.test.ts`).

**Shipping locales.** `SUPPORTED_LOCALES` in `packages/i18n/src/locales.ts` is the single
source of truth — adding a locale there is what makes it appear in the Settings picker and
the optional onboarding step, and what `lingui.config.ts` must list. Every enabled locale
must be **fully translated**: `compile --strict` fails the build on a missing message, so
finish a translation before adding its locale. Native language names live in `LOCALE_LABELS`
and are never translated — someone stuck in the wrong language has to recognize their own.
Relative times use `formatRelativeTime`/`formatCompactRelativeTime`, not hand-rolled
"3d ago" helpers; `Intl` already knows every locale's wording.

Three traps worth knowing before you touch catalogs:

- **Editing English copy re-keys the message.** The text is the id, so an edit creates a
  new entry that is empty in every locale and `check:i18n` lists it. If the edit was cosmetic,
  the old translations are still in `git diff` on the catalogs to copy from.
- **Regenerate from a clean tree.** `lingui.config.ts` keeps `messages.po` deterministic:
  `orderBy: "message"` fixes entry order, and `origins: false` drops the `#:` file
  references, whose order follows filesystem traversal and differs between macOS and
  Linux. A catalog regenerated on top of local experiments will still commit noise.
- **`bun test` runs uncompiled source.** The Lingui macro rewrites `` message: `${n} items` ``
  into a placeholder message plus values at build time, so the catalog stores `{n} items`.
  Tests see neither, which is why `apps/desktop/test-setup.ts` shims the macros and `i18n._`.
  Mock that module with a Proxy, never a spread — `i18n` is a class instance and a spread
  drops `load`/`activate`.

## Comments

Never comment unless the thing can never be self-describing in the code. Name it, structure it,
or type it first; a comment is the last resort for what the code genuinely cannot say — a
constraint that lives outside the repo, or a trap the next reader would walk into. Rationale goes
in the commit message and the PR.

## Tests

CI runs every suite on each push, and the whole run is meant to stay near two minutes. A test
earns its place by catching a regression quickly.

- **No real waiting.** A test that needs more than bun's default 5 s timeout is too slow. Do not
  raise the timeout: pass the delay, clock or retry count in and test with a small value. Never
  wait for a real network or process timeout to fire.
- **One test per behaviour.** Stress, fuzz and "adversarial" suites that build many real git
  repositories or processes do not go in the repo. When a probe finds a bug, keep the one
  regression test for it.
- **Any order, clean checkout.** Each package's suite runs in one process, in an order that differs
  between machines, with no root `.env`. Do not `mock.module` a module that other files import for
  real (`env`, a client, a logger). Give the code its input instead: a parameter, a placeholder in
  the package's test preload, or a local server.
- **A flaky test is a broken test.** Fix the cause or delete it. Do not add retries or longer
  timeouts.
- **Node-only suites** (real PTYs, `node:test`) are `*.node-test.ts` files run by a turbo task, so
  they run beside the bun suites and not after them.

## Further reading

- `.agents/skills/`: CDP UI verification, design decisions, redesign, Organon settings and ticket
  format. Read the matching `SKILL.md` when a task fits its description.
- `docs/agent-tooling.md`: where commands, skills, and per-agent-CLI config live.
- `docs/plugins.md`: the bundled `organon` plugin and how its skills are provisioned.
- `docs/environment-variables.md`: the runtime variables the launchers and the host set.
- `apps/desktop/AGENTS.md`: desktop specifics (persisted renderer state).

## Contributor responsibility

Contributors are responsible for every change they submit, including agent-generated code.
They must understand the changes, review the diff, and verify the behavior before requesting
review.

- Ask for clarification when a request lacks enough context to make a correct change.
- Explain changes and validation so the contributor can review and understand the result.
- Agents may write commit messages and PR descriptions, commit changes, push branches, create
  PRs, and address review feedback when authorized by the user.
- Only post replies to reviewers when the user explicitly authorizes it.
- Never claim that checks passed or behavior was verified unless it actually was.

## Code standards

- Keep code comments concise (usually 1-2 lines)
- Avoid redundant or excessive inline commentary
- Use ASD-STE100 Simplified Technical English, simple wordings

### Examples

```c++
  // Good (no comment)

  std::string module_name =
    fmt::format("{}_{:x}", name_, std::hash<std::string>{}(source_));

  // Bad (excessive comment for explicit code)

  // The module cache is keyed on this name, so it has to include the source:
  // two kernels sharing a name but not a body would otherwise both run
  // whichever was compiled first. Same fix as 3833 on the Metal side.
```
