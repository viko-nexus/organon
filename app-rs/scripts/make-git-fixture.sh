#!/bin/bash
# Builds git repositories that reach the cases the git reads handle, and points workspaces in
# the scratch database at them. Called by prepare-recording.sh; prints the environment it adds.
#
#   app-rs/scripts/make-git-fixture.sh <scratch-dir>
set -euo pipefail
S=$(cd "$1" && pwd)
G="$S/gitfix"
rm -rf "$G"
mkdir -p "$G"
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME="Fixture Author" GIT_AUTHOR_EMAIL=author@example.com
export GIT_COMMITTER_NAME="Fixture Author" GIT_COMMITTER_EMAIL=author@example.com
q() { git -C "$1" "${@:2}" >/dev/null 2>&1; }

# A bare "origin" and a clone, so origin/HEAD exists as after `git clone`.
git init -q --bare -b main "$G/origin.git"
git init -q -b main "$G/seed"
printf 'one\n' > "$G/seed/a.txt"; printf 'keep\n' > "$G/seed/old-name.txt"
head -c 512 /dev/urandom > "$G/seed/blob.bin"
q "$G/seed" add -A; q "$G/seed" commit -m "root commit"
q "$G/seed" remote add origin "$G/origin.git"; q "$G/seed" push -u origin main
git clone -q "$G/origin.git" "$G/main"
q "$G/main" checkout -b feature
q "$G/main" mv old-name.txt new-name.txt
printf 'two\n' >> "$G/main/a.txt"; head -c 512 /dev/urandom > "$G/main/blob.bin"; rm "$G/main/blob.bin"
printf 'fresh\n' > "$G/main/added.txt"
q "$G/main" add -A; q "$G/main" commit -m "rename, change, add	with a tab"
RENAME_COMMIT=$(git -C "$G/main" rev-parse HEAD)
ROOT_COMMIT=$(git -C "$G/main" rev-list --max-parents=0 HEAD)
printf 'ünïcode\n' > "$G/main/ünïcode file.txt"; q "$G/main" add "ünïcode file.txt"; q "$G/main" commit -m "second ahead"
q "$G/main" config branch.feature.base main
q "$G/main" branch extra-branch main
# Working tree state: staged, unstaged, staged rename, untracked.
printf 'staged\n' > "$G/main/staged.txt"; q "$G/main" add staged.txt
printf 'unstaged change\n' >> "$G/main/a.txt"
q "$G/main" mv new-name.txt renamed-again.txt
mkdir -p "$G/main/new dir"; printf 'u\n' > "$G/main/new dir/untracked.txt"

# A merge conflict.
git init -q -b main "$G/conflict"
printf 'base\n' > "$G/conflict/c.txt"; q "$G/conflict" add -A; q "$G/conflict" commit -m base
q "$G/conflict" checkout -b other; printf 'other\n' > "$G/conflict/c.txt"; q "$G/conflict" commit -am other
q "$G/conflict" checkout main; printf 'mine\n' > "$G/conflict/c.txt"; q "$G/conflict" commit -am mine
q "$G/conflict" merge other || true

# A branch that tracks origin, one commit ahead and one behind.
git clone -q "$G/origin.git" "$G/tracking"
printf 'local\n' > "$G/tracking/local.txt"; q "$G/tracking" add -A; q "$G/tracking" commit -m "local ahead"
printf 'remote\n' > "$G/seed/remote.txt"; q "$G/seed" add -A; q "$G/seed" commit -m "remote ahead"; q "$G/seed" push origin main
q "$G/tracking" fetch origin

# No commits yet, and a detached HEAD.
git init -q -b trunk "$G/unborn"; printf 'x\n' > "$G/unborn/x.txt"
git clone -q "$G/origin.git" "$G/detached"; q "$G/detached" checkout --detach HEAD

sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, updated_at) values
  ('gitfix-main', null, '$G/main', 'feature', 'gitfix main', 'session', 1789000000001, 0),
  ('gitfix-conflict', null, '$G/conflict', 'main', 'gitfix conflict', 'session', 1789000000002, 0),
  ('gitfix-unborn', null, '$G/unborn', 'trunk', 'gitfix unborn', 'session', 1789000000003, 0),
  ('gitfix-detached', null, '$G/detached', 'main', 'gitfix detached', 'session', 1789000000004, 0),
  ('gitfix-gone', null, '$G/does-not-exist', 'main', 'gitfix gone', 'session', 1789000000005, 0),
  ('gitfix-tracking', null, '$G/tracking', 'main', 'gitfix tracking', 'session', 1789000000006, 0);
SQL
echo "export RENAME_COMMIT=$RENAME_COMMIT ROOT_COMMIT=$ROOT_COMMIT"
