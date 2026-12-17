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

# Every kind of change git.getStatus tells apart: renames git finds only among untracked files,
# collapsed untracked folders, ignored ones, binary, media and large files, intent to add.
git clone -q "$G/origin.git" "$G/status"
q "$G/status" checkout -b changes
for f in moved gone typed mode edited; do printf '%s\nline 2\nline 3\nline 4\nline 5\n' $f > "$G/status/$f.txt"; done
printf '*.log\nbuild/\n' > "$G/status/.gitignore"
q "$G/status" add -A; q "$G/status" commit -m "base of the changes"
( cd "$G/status"
  mkdir -p build/deep fresh/inner fresh/build
  printf 'x\n' > build/deep/a.o; printf 'x\n' > app.log; printf 'x\n' > fresh/app.log; printf 'x\n' > fresh/build/b.o
  printf 'one\ntwo' > fresh/inner/open.txt; printf 'ü\n' > 'fresh/ünï code.txt'; printf 'x\n' > 'fresh/[a]*.txt'
  mv moved.txt moved-here.txt; printf 'more\n' >> moved-here.txt
  rm gone.txt; rm typed.txt; ln -s a.txt typed.txt; chmod +x mode.txt
  printf 'staged\n' >> edited.txt; git add edited.txt; printf 'then\n' >> edited.txt
  git mv a.txt a-moved.txt; printf 'after\n' >> a-moved.txt
  printf 'planned\n' > planned.txt; git add -N planned.txt
  printf 'a\0b\n' > nul.dat; printf 'text\n' > Picture.PNG; : > empty.txt
  head -c 1100000 /dev/zero | tr '\0' 'a' > large.txt; ln -s /etc/hosts outside; ln -s nowhere dangling
  git init -q nested; printf 'n\n' > nested/n.txt; git -C nested add -A; git -C nested commit -m nested ) >/dev/null 2>&1

# No commits yet, and a detached HEAD.
git init -q -b trunk "$G/unborn"; printf 'x\n' > "$G/unborn/x.txt"
git clone -q "$G/origin.git" "$G/detached"; q "$G/detached" checkout --detach HEAD

# Files for resolveFileReference: duplicate names, ignored and dot-named folders, a symlink.
mkdir -p "$G/refs" && cd "$G/refs" && git init -q -b main
mkdir -p src/deep/util lib packages/a/src packages/b/src docs dist node_modules/x .hidden a b
for f in src/index.ts lib/index.ts src/deep/util/index.ts packages/a/src/util.ts packages/b/src/util.ts \
  docs/readme.md dist/index.ts node_modules/x/index.ts .hidden/index.ts app.tsbuildinfo a/Ä.ts b/a.ts a/a.ts; do
  printf 'x\n' > "$f"
done
ln -s src/index.ts link.ts
mkdir -p .organon && printf '[setup]\n' > .organon/config.toml && printf '# local\n' > .organon/config.local.toml
cd - >/dev/null
# Files for searchFiles and searchContent: matches by case, column and line, long and indented
# lines, CRLF, an astral name, hidden, git-ignored, oversized and ignored-folder files.
mkdir -p "$G/search" && cd "$G/search" && git init -q -b main
mkdir -p src/deep docs .hidden node_modules/x dist
printf 'const needle = 1;\n// needle needle\nno match\nlast needle\nfourth needle\n' > src/alpha.ts
printf 'export const Needle = 2;\n' > src/beta.ts
printf '   indented needle with spaces   \r\nsecond\tneedle\r\n' > src/crlf.txt
printf 'na\xc3\xafve \xf0\x9f\x98\x80 needle after astral\n' > src/deep/unicode.txt
printf '%0200d needle at the end of a long line\n' 0 > src/deep/long.txt
printf '# Needle docs\n\nNEEDLE upper\n' > docs/Needle.md
printf 'needle in hidden\n' > .hidden/secret.txt
printf 'needle in ignored\n' > ignored.log && printf 'ignored.log\n' > .gitignore
printf 'needle in node_modules\n' > node_modules/x/needle.js
printf 'needle in dist\n' > dist/needle.js
printf 'needle\0binary\n' > src/blob.bin
head -c 1100000 /dev/zero | tr '\0' 'a' > big.txt && printf '\nneedle\n' >> big.txt
printf 'x\n' > $'src/\xf0\x9f\x98\x80.ts'
for f in z.ts zz.ts src/needle_util.ts src/deep/needle.test.ts; do printf 'haystack\n' > "$f"; done
cd - >/dev/null
# Names the comparator cannot tell apart (case only), and a backslash in a file name, which the
# original turns into a folder.
mkdir -p "$G/case-tie/app" "$G/case-tie/lib" && git -C "$G/case-tie" init -q -b main
printf 'x\n' > "$G/case-tie/app/README.md" && printf 'x\n' > "$G/case-tie/lib/readme.md"
mkdir -p "$G/backslash/foo" && git -C "$G/backslash" init -q -b main
printf 'x\n' > "$G/backslash/foo\\bar.ts" && printf 'x\n' > "$G/backslash/foo/baz.ts"
mkdir -p "$G/json-config/.organon" && printf '{"setup":["echo hi"]}' > "$G/json-config/.organon/config.json"
mkdir -p "$G/no-config"

sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, updated_at) values
  ('gitfix-main', null, '$G/main', 'feature', 'gitfix main', 'session', 1789000000001, 0),
  ('gitfix-conflict', null, '$G/conflict', 'main', 'gitfix conflict', 'session', 1789000000002, 0),
  ('gitfix-unborn', null, '$G/unborn', 'trunk', 'gitfix unborn', 'session', 1789000000003, 0),
  ('gitfix-detached', null, '$G/detached', 'main', 'gitfix detached', 'session', 1789000000004, 0),
  ('gitfix-gone', null, '$G/does-not-exist', 'main', 'gitfix gone', 'session', 1789000000005, 0),
  ('gitfix-tracking', null, '$G/tracking', 'main', 'gitfix tracking', 'session', 1789000000006, 0),
  ('gitfix-status', null, '$G/status', 'changes', 'gitfix status', 'session', 1789000000011, 0),
  ('gitfix-refs', null, '$G/refs', 'main', 'gitfix refs', 'session', 1789000000007, 0),
  ('gitfix-search', null, '$G/search', 'main', 'gitfix search', 'session', 1789000000008, 0),
  ('gitfix-case-tie', null, '$G/case-tie', 'main', 'gitfix case tie', 'session', 1789000000009, 0),
  ('gitfix-backslash', null, '$G/backslash', 'main', 'gitfix backslash', 'session', 1789000000010, 0);
insert into projects (id, repo_path, name, created_at, updated_at, deleted_at) values
  ('11111111-1111-4111-8111-111111111111', '$G/refs', 'toml config', 1, 1, null),
  ('22222222-2222-4222-8222-222222222222', '$G/json-config', 'json config', 1, 1, null),
  ('33333333-3333-4333-8333-333333333333', '$G/no-config', 'no config', 1, 1, null),
  ('44444444-4444-4444-8444-444444444444', '$G/refs', 'deleted', 1, 1, 1789000000000),
  ('55555555-5555-4555-8555-555555555555', '$G/search', 'search', 1, 1, null);
SQL
echo "export RENAME_COMMIT=$RENAME_COMMIT ROOT_COMMIT=$ROOT_COMMIT GITFIX=$G"
