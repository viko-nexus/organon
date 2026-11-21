> **Retired on 2026-11-18.** Organon is a hard fork (D-14 in
> [decisions.md](../product/decisions.md)); upstream is no longer merged. Kept for history.

# Upstream sync

> **Removed upstream operations material (D-42, 2026-11-21).** Upstream's docs and tools for its
> own hosted service (status page, staging, deploy previews, domain move, incident triage, compare
> pages, contact files) were deleted from `app/`. The tag
> [`upstream-cloud-reference`](https://github.com/viko-nexus/organon/tree/upstream-cloud-reference)
> marks the last commit that has them; read one with
> `git show upstream-cloud-reference:app/docs/deploy-workflows.md`.

Upstream Paradev lives at the root of its repo; ours lives in `app/`. Merges therefore use the
`subtree` option, which maps upstream's root onto `app/`.

## Remotes

```bash
git remote -v
# origin    https://github.com/viko-nexus/organon.git (fetch/push)
# upstream  https://github.com/paradevai/paradev.git  (fetch)
# upstream  DISABLED                                  (push)
```

A fresh clone needs the upstream remote added again:

```bash
git remote add upstream https://github.com/paradevai/paradev.git
git remote set-url --push upstream DISABLED
```

## Sync steps

```bash
git fetch upstream main
git switch -c sync/upstream-$(date +%F) origin/main
git merge -X subtree=app upstream/main
# resolve conflicts, then run the specific tests for the packages that changed
git push -u origin sync/upstream-$(date +%F)
# open a PR with an assignee and a label, merge after review
```

Why `-X subtree=app`: our first commit after the copy moved 15,798 files into `app/`. The option
tells git where upstream's files live, instead of relying on rename detection across that many
moved files.

**Not yet tested on a real sync.** On 2026-11-17 upstream had no commits after `0f39bae`. The first
sync must confirm that the merge only touches paths under `app/`:

```bash
git diff --name-only origin/main...HEAD | grep -v '^app/'   # must print nothing
```

## Rules

- Never sync straight onto `main`. Always a `sync/upstream-<date>` branch and a PR.
- When upstream changes code we have changed, keep our behaviour (no Paradev servers, our naming)
  and take their fix around it.
- Log each sync below.

## Sync log

| Date | Upstream commit | PR | Notes |
|---|---|---|---|
| 2026-11-17 | [`0f39bae`](https://github.com/paradevai/paradev/commit/0f39bae78889d2d3f23510190b01d7fe67a979b9) | – | Initial copy (phase 0). |
