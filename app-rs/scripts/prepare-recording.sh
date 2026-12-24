#!/bin/bash
# Prepares a scratch folder to record the original host-service from, then prints the
# environment the call files need.
#
#   app-rs/scripts/prepare-recording.sh <scratch-dir>
#
# - copies Organon's host database read-only (sqlite3 .backup) and seeds the copy with tags,
#   tag folders and one archived workspace, so the cases reach those paths;
# - builds a filesystem fixture: odd names for sorting, invalid UTF-8, binary data, symlinks;
# - adds a workspace whose root is a write fixture, with a folder outside it (wave 2c);
# - fills the attachment store with entries good and broken (wave 2d);
# - writes a random secret, and marks the folder as a scratch folder for the write harness.
# Nothing outside <scratch-dir> is written. Run run-original-host.sh next.
set -euo pipefail
S=$(mkdir -p "$1" && cd "$1" && pwd -P)
LIVE=$(ls "$HOME"/.organon/host/*/host.db | head -1)
mkdir -p "$S/data" "$S/home"
rm -f "$S/data/host.db" "$S/data/host.db-wal" "$S/data/host.db-shm"
sqlite3 "file:$LIVE?mode=ro" ".backup $S/data/host.db"
openssl rand -hex 16 > "$S/secret"
# The write harness (record/replay --effects) restores only folders marked this way.
printf 'organon-next recording scratch folder\n' > "$S/.organon-next-scratch"

pick() { sqlite3 "$S/data/host.db" "$1"; }
WORKSPACE_ID=$(pick "select id from workspaces where archived_at is null and project_id is not null order by created_at limit 1")
SECOND_WORKSPACE_ID=$(pick "select id from workspaces where archived_at is null and id != '$WORKSPACE_ID' order by created_at limit 1")
ARCHIVED_WORKSPACE_ID=$(pick "select id from workspaces where archived_at is null and id not in ('$WORKSPACE_ID','$SECOND_WORKSPACE_ID') order by created_at desc limit 1")
PROJECT_ID=$(pick "select id from projects order by id limit 1")
sqlite3 "$S/data/host.db" <<SQL
update workspaces set archived_at = 1789000000000, archive_reason = 'merged' where id = '$ARCHIVED_WORKSPACE_ID';
insert into workspace_tags values
  ('$WORKSPACE_ID','b','',1), ('$WORKSPACE_ID','a_1','user-1',1),
  ('$WORKSPACE_ID','ä','user-2',1), ('$SECOND_WORKSPACE_ID','x','',1);
insert into tag_folder_settings values
  ('sessions','a b','','A B','#ff0000',1,1), ('sessions','a-b','user-1',null,null,null,1),
  ('sessions','a-b','','shared',null,2,1), ('$PROJECT_ID','ä','',null,null,null,1),
  ('$PROJECT_ID','a1','user-2',null,null,null,1);
SQL

# Projects for wave 3a: a deleted one with two workspaces deleted with it and one archived
# earlier; one with a trailing slash, no update time, odd sparse paths and three workspaces;
# one whose folder is missing, one whose path is a file, and one with sparse paths that are not
# JSON. Deleted recently, so the host's purge at start keeps it. Every name is set: the host
# fills empty names at start and stamps them, which would race the recording. No terminal rows:
# the host's reaper ends sessions no daemon holds; the Rust unit tests cover them.
P="$S/p3a"
rm -rf "$P"; mkdir -p "$P/odd"; printf 'x' > "$P/a-file"
P3A=3a000000-0000-4000-8000-0000000000
DELETED_AT=$(( $(date +%s) * 1000 - 86400000 ))
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, name, created_at, updated_at, deleted_at, deleted_by_user_id) values
  ('${P3A}01', '$P/deleted-repo/', 'Deleted', 1789000000000, 1789000000000, $DELETED_AT, 'user-1');
insert into projects (id, repo_path, name, created_at, updated_at, branch_prefix_mode, branch_prefix_custom,
  sparse_checkout_paths, naming_instructions, repo_owner, repo_name, repo_url, worktree_base_dir, icon, color) values
  ('${P3A}02', '$P/odd/', 'Odd', 1789000000000, 0, 'custom', 'feat',
   '["./web/", "web", " ..\\\\x ", "-flag", "a\\\\b/", 5, "", ".", "x/-y", "deep/one//"]', 'use ids',
   'acme', 'odd', 'https://github.com/acme/odd', '/tmp/wt', 'none', '#00ff00');
insert into projects (id, repo_path, name, created_at, updated_at) values
  ('${P3A}03', '$P/missing', 'Missing', 1789000000001, 1789000000002),
  ('${P3A}04', '$P/a-file', 'A file', 1789000000001, 1789000000002);
insert into projects (id, repo_path, name, created_at, updated_at, sparse_checkout_paths) values
  ('${P3A}05', '$P/odd', 'Bad sparse', 1789000000001, 1789000000002, '{oops');
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at, archive_reason) values
  ('${P3A}11', '${P3A}01', '$P/deleted-repo', 'main', 'gone one', 'local', 1789000000000, $DELETED_AT, 'deleted'),
  ('${P3A}12', '${P3A}01', '$P/deleted-wt', 'feat', 'gone two', 'worktree', 1789000000000, $DELETED_AT, 'deleted'),
  ('${P3A}13', '${P3A}01', '$P/old-wt', 'old', 'merged earlier', 'worktree', 1789000000000, 1788000000000, 'merged');
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, created_by_user_id, last_activity_at) values
  ('${P3A}21', '${P3A}02', '$P/odd', null, 'busy', 'local', 1789000000000, 'user-1', 1789000000500),
  ('${P3A}22', '${P3A}02', '$P/odd', null, 'quiet', 'local', 1789000000001, null, null),
  ('${P3A}23', '${P3A}02', '$P/odd', null, 'only agent time', 'local', 1789000000002, 'user-2', 1789000000100);
SQL

F="$S/fsfix"
rm -rf "$F"
mkdir -p "$F/dir a" "$F/Zdir" "$F/ädir" "$F/.hidden-dir" "$F/meta"
printf 'héllo wörld\n' > "$F/text.txt"
printf '\xef\xbb\xbfbom then \xff\xfe bad \xe2\x82 end' > "$F/bad-utf8.txt"
head -c 3000 /dev/urandom > "$F/blob.bin"
: > "$F/empty"
for name in "a b" a_1 a1 B .dotfile; do printf 'x' > "$F/$name"; done
ln -s "dir a" "$F/link-to-dir"; ln -s text.txt "$F/link-to-file"; ln -s nowhere "$F/dangling"
printf 'meta file\n' > "$F/meta/file.txt"; ln -s file.txt "$F/meta/link"; ln -s gone "$F/meta/dangling"

# The Claude config folder the isolated host reads (HOME=$S/home): user skills, two plugins
# (one enabled), a customized shipped role and an agent file with odd frontmatter. The host
# seeds the shipped roles that are missing when it starts.
C="$S/home/.claude"
rm -rf "$C" "$S/plugins"
mkdir -p "$C/agents" "$C/skills/no-skill-md" "$C/plugins"
for skill in alpha Beta éclair zeta; do
  mkdir -p "$C/skills/$skill"; printf '# %s\n' "$skill" > "$C/skills/$skill/SKILL.md"
done
for skill in one two; do
  mkdir -p "$S/plugins/pa/skills/$skill"; printf 'x\n' > "$S/plugins/pa/skills/$skill/SKILL.md"
done
mkdir -p "$S/plugins/pb/skills/three"; printf 'x\n' > "$S/plugins/pb/skills/three/SKILL.md"
printf '{"enabledPlugins": {"pa@mk": true, "pb@mk": false, "pc@mk": true}}\n' > "$C/settings.json"
printf '{"plugins": {"pa@mk": [{"installPath": "%s"}], "pb@mk": [{"installPath": "%s"}], "pc@mk": [{"installPath": ""}]}}\n' \
  "$S/plugins/pa" "$S/plugins/pb" > "$C/plugins/installed_plugins.json"
printf -- '---\nname: analyst\ndescription: Changed by hand\ncolor: green\nmemory: local\n---\n\nA customized analyst.\n' > "$C/agents/analyst.md"
printf -- '---\nlead line\nname: custom-a\ndescription: "Quoted: yes"\nskills:\n  - alpha\n  -Beta\n  - '"'"'plugin:one'"'"'\nmemory: "project"\nextra:\n  nested: 1\n---\n\nPersona line\n\n<!-- organon:skills -->\n## Skills\nold\n<!-- /organon:skills -->\n\nTail\n' > "$C/agents/custom-a.md"

# Project config folders for wave 2b: a call points a project at one of them.
K="$S/cfgfix"
rm -rf "$K"
mk() { mkdir -p "$K/$1/.organon"; printf '%s' "$3" > "$K/$1/.organon/$2"; }
mk toml config.toml $'[terminals.dev]\nrun = "bun dev"\ndefault = true\ncwd = " web "\n\n[terminals.api]\nrun = ["bun api", "  "]\n\n[ports.web]\ndefault = 3000.0\n'
mk toml config.local.toml $'[terminals.dev]\ndefault = false\n[terminals.api]\ndefault = true\n'
mk toml-only config.toml $'[setup]\nrun = "bun install"\n'
mk toml-syntax config.toml $'[terminals.dev\nrun = "x"\n'
mk toml-schema config.toml $'[terminals.Dev]\nrun = "x"\ndefault = true\n'
mk toml-date config.toml $'[terminals.dev]\nrun = 1979-05-27\n'
mk toml-local-bad config.toml $'[terminals.dev]\nrun = "x"\ndefault = true\n'
mk toml-local-bad config.local.toml $'oops = 1\n'
mk v1 config.json '{"setup": ["bun i"], "run": ["bun dev"], "cwd": " app ", "extra": 1}'
mk v1 config.local.json '{"run": {"before": ["echo before"], "after": ["echo after"]}, "setup": ["local setup"]}'
mk v1-multi config.json '{"run": ["a", "b"], "teardown": ["t"]}'
mk v1-bad-cwd config.json '{"run": ["x"], "cwd": "   "}'
mk v1-bad-json config.json '{"run": ["x"],'
mk v1-numbers config.json $'{"b": 1.0, "2": "two", "a": 1e21, "c": 0.000001, "d": [1, {"e": null}], "1": true}'
mkdir -p "$K/scripts/.organon"
printf 'echo setup\n' > "$K/scripts/.organon/setup.sh"; printf "echo run\n" > "$K/scripts/.organon/run.sh"
mkdir -p "$K/scripts/.organon" && cp "$K/scripts/.organon/run.sh" "$K/scripts/.organon/it's.sh"
mkdir -p "$K/empty" "$K/git-repo/.git/info" "$K/git-file"
printf '# existing\n/.organon/other' > "$K/git-repo/.git/info/exclude"
printf 'gitdir: /nowhere\n' > "$K/git-file/.git"
mkdir -p "$K/override/.organon" "$S/home/.organon/projects$K/override"
printf '{"run": ["from repo"]}' > "$K/override/.organon/config.json"
printf '{"run": ["from user override"], "setup": ["s"]}' > "$S/home/.organon/projects$K/override/config.json"

# The write fixture for wave 2c: a workspace rooted at $W, symlinks into and out of it, and a
# folder outside it. a.txt has a fixed time, so its revision is known before a call.
W="$S/wfix"; O="$S/wfix-outside"
WRITE_WORKSPACE_ID=44444444-4444-4444-8444-444444444444
rm -rf "$W" "$O"
mkdir -p "$W/dir/sub" "$W/empty-dir" "$W/nonempty-dir" "$W/busy-dir" "$O/inner"
printf 'hello' > "$W/a.txt"; touch -t 202601020304.05 "$W/a.txt"
printf '#!/bin/sh\n' > "$W/exec.sh"; chmod 755 "$W/exec.sh"
printf 'foo' > "$W/Foo.txt"; printf 'x' > "$W/nonempty-dir/x"; printf 'outside' > "$O/file.txt"
: > "$W/busy-dir/busy"; for n in $(seq 2 100); do : > "$W/busy-dir/busy-$n"; done
ln -s a.txt "$W/link-in"; ln -s "$O/file.txt" "$W/link-out"; ln -s "$O" "$W/linkdir-out"
ln -s missing "$W/dangling-in"; ln -s "$O/missing" "$W/dangling-out"
A_REVISION="$(stat -f %m "$W/a.txt")000:5"
sqlite3 "$S/data/host.db" "insert into workspaces (id, project_id, worktree_path, branch, name, created_at)
  values ('$WRITE_WORKSPACE_ID', null, '$W', 'main', 'write fixture', 1789000000000);"

# The attachment store for wave 2d (HOST_MANIFEST_DIR=$S/home/.organon/host): entries whose
# metadata is fine, odd (key order, no lastUsedAt), too large, broken or not an object, a
# missing file, file-id index entries that do and do not name their attachment, and folders
# that are a file or a symlink.
T="$S/home/.organon/host/attachments"
rm -rf "$T"; mkdir -p "$T/.by-file-id"
A=a1a1a1a1-0000-4000-8000-0000000000
# The host sweeps the store when it starts: an entry unused for 30 days is removed, one with no
# lastUsedAt is stamped. A recent time keeps the entries that need to stay as they are.
RECENT=$(( $(date +%s) * 1000 - 86400000 ))
meta() { mkdir -p "$T/$1"; cat > "$T/$1/metadata.json"; }
meta ${A}01 <<JSON
{
  "attachmentId": "${A}01",
  "mediaType": "image/png",
  "sizeBytes": 3,
  "createdAt": 1700000000000,
  "lastUsedAt": ${RECENT},
  "fileId": "f1f1f1f1-0000-4000-8000-000000000001"
}
JSON
printf 'PNG' > "$T/${A}01/${A}01.png"
printf '%s' "${A}01" > "$T/.by-file-id/f1f1f1f1-0000-4000-8000-000000000001"
meta ${A}02 <<JSON
{"b": 1, "2": "two", "attachmentId": "${A}02", "mediaType": " IMAGE/PNG ; q=1", "sizeBytes": 3, "extra": {"9": true, "a": [1.0, 1e21, -0, 12345678901234567890]}, "originalFilename": "h\u00e9llo \u2028 \"q\" \u001f.png"}
JSON
printf 'abc' > "$T/${A}02/${A}02.png"
meta ${A}03 <<JSON
{"attachmentId": "${A}03", "mediaType": "text/plain", "sizeBytes": 26214401, "lastUsedAt": ${RECENT}}
JSON
printf 'big' > "$T/${A}03/${A}03.txt"
printf '{oops' | meta ${A}04
printf '{"attachmentId": "%s", "mediaType": "image/png", "sizeBytes": 3}' "${A}05" | meta ${A}05
printf '{"attachmentId": "%s", "mediaType": "application/x-unknown", "sizeBytes": 1}' "${A}06" | meta ${A}06
printf 'x' > "$T/${A}06/${A}06.bin"
printf '{"attachmentId": "%s", "mediaType": "image/png", "sizeBytes": 3, "fileId": "f7f7f7f7-0000-4000-8000-000000000007"}' "${A}07" | meta ${A}07
printf 'PNG' > "$T/${A}07/${A}07.png"
printf '%s' "${A}01" > "$T/.by-file-id/f7f7f7f7-0000-4000-8000-000000000007"
printf '{"attachmentId": "%s", "mediaType": "image/png", "sizeBytes": 3, "fileId": 5}' "${A}08" | meta ${A}08
printf 'PNG' > "$T/${A}08/${A}08.png"
printf '{"attachmentId": "%s", "mediaType": "image/png", "sizeBytes": 3, "__proto__": {"x": 1}}' "${A}09" | meta ${A}09
printf 'PNG' > "$T/${A}09/${A}09.png"
printf 'null' | meta ${A}0a
printf 'a file, not a folder' > "$T/${A}0b"
meta ${A}0c <<'JSON'
{"mediaType": "image/png", "sizeBytes": 3, "originalFilename": "\ud800"}
JSON
printf 'PNG' > "$T/${A}0c/${A}0c.png"
ln -s "${A}01" "$T/${A}0d"
printf '"just text"' | meta ${A}0e

GIT_ENV=$("$(dirname "$0")/make-git-fixture.sh" "$S")
# Wave 3a, second part: projects on the git fixture, with a worktree on a branch, a prunable
# one (its folder removed), a detached one, and workspaces matched by path, by branch, or not
# at all. Each row's branch is the one checked out: the host's pull request sweep rewrites a
# row whose branch differs from its worktree's, which would race the recording. The archived
# row's folder does not exist: the host finishes an archived row's delete at start when its
# folder is still there.
G="$S/gitfix"
P3B=3a200000-0000-4000-8000-0000000000
git -C "$G/main" worktree add -q "$G/wt-feature" -b wt-branch main >/dev/null 2>&1
git -C "$G/main" worktree add -q "$G/wt-gone" -b gone-branch main >/dev/null 2>&1
rm -rf "$G/wt-gone"
git -C "$G/main" worktree add -q --detach "$G/wt-detached" main >/dev/null 2>&1
# Wave 3a, third part: worktrees other tools left in the isolated host's home. Found: one in
# Conductor's and one in T3 Code's folders, and one at Claude Squad's single level. Not found:
# a detached one, one a workspace tracks, and one whose repository is a tool's own clone.
H="$S/home"
mkdir -p "$H/conductor/workspaces/main" "$H/.t3/worktrees/proj" "$H/.claude-squad/worktrees" \
  "$H/emdash/worktrees" "$H/orca/workspaces/x" "$H/conductor/cloud-workspaces"
git -C "$G/main" worktree add -q "$H/conductor/workspaces/main/ws-one" -b ext-one main >/dev/null 2>&1
git -C "$G/main" worktree add -q "$H/.t3/worktrees/proj/ws-two" -b ext-two main >/dev/null 2>&1
git -C "$G/main" worktree add -q "$H/.claude-squad/worktrees/sq" -b ext-sq main >/dev/null 2>&1
git -C "$G/main" worktree add -q --detach "$H/emdash/worktrees/det" main >/dev/null 2>&1
git -C "$G/main" worktree add -q "$H/orca/workspaces/x/ws-tracked" -b ext-tracked main >/dev/null 2>&1
git clone -q "$G/origin.git" "$H/conductor/cloud-workspaces/clone" >/dev/null 2>&1
git -C "$H/conductor/cloud-workspaces/clone" worktree add -q "$H/conductor/workspaces/cloned/ws-tool" -b tool-branch >/dev/null 2>&1
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, name, created_at, updated_at) values
  ('${P3B}01', '$G/main', 'gitfix main', 1789000000000, 1789000000000),
  ('${P3B}02', '$G/unborn', 'gitfix unborn', 1789000000000, 1789000000000),
  ('${P3B}03', '$G/detached', 'gitfix detached', 1789000000000, 1789000000000);
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${P3B}11', '${P3B}01', '$G/main', 'feature', 'main checkout', 'local', 1789000000000, null),
  ('${P3B}12', '${P3B}01', '$G/wt-feature', 'wt-branch', 'by path', 'worktree', 1789000000001, null),
  ('${P3B}13', '${P3B}01', '/nowhere/else', 'extra-branch', 'by branch', 'worktree', 1789000000002, null),
  ('${P3B}14', '${P3B}01', '$G/wt-archived-gone', 'archived-one', 'archived', 'worktree', 1789000000003, 1789000000004),
  ('${P3B}15', '${P3B}01', '$H/orca/workspaces/x/ws-tracked', 'ext-tracked', 'tracked elsewhere', 'worktree', 1789000000005, null);
update projects set repo_url = 'https://github.com/Acme/Demo' where id = '${P3B}03';
SQL
# Wave 3c, first part: a repository with every kind of change for the index writes, a
# detached one, and a plain folder (a workspace with no branch and no .git, D-77). The harness
# restores the whole folder before each call and compares each .git by what git reads.
C3="$S/g3c"
W3C=3c000000-0000-4000-8000-0000000000
mkdir -p "$C3/plain"
fixgit() { git -c user.name=Fixture -c user.email=fixture@example.com -c commit.gpgsign=false "$@"; }
fixgit init -q -b main "$C3/dirty"
( cd "$C3/dirty"
  printf 'keep\n' > keep.txt; printf 'mod\n' > mod.txt; printf 'del\n' > del.txt
  printf 'ren\n' > ren-old.txt; printf 'staged\n' > staged-mod.txt
  fixgit add -A && fixgit commit -qm base
  printf 'changed\n' >> mod.txt; rm del.txt
  printf 'staged change\n' >> staged-mod.txt; fixgit add staged-mod.txt
  printf 'added\n' > added.txt; fixgit add added.txt
  fixgit mv ren-old.txt ren-new.txt
  printf 'loose\n' > untracked.txt; mkdir newdir; printf 'inner\n' > newdir/inner.txt
  fixgit config branch.main.base develop )
fixgit clone -q "$C3/dirty" "$C3/detached" >/dev/null 2>&1
git -C "$C3/detached" checkout -q --detach
# Wave 3c, second part: commits. The repositories name their author, and both hosts commit
# with one fixed date, so a commit's hash is the same on both: the original's git reads its
# environment from a login shell, which reads these files in the scratch home.
FIXED_GIT_DATE="2026-01-02T03:04:05+00:00"
for f in .zshenv .bash_profile; do
  printf 'export GIT_AUTHOR_DATE="%s" GIT_COMMITTER_DATE="%s"\n' "$FIXED_GIT_DATE" "$FIXED_GIT_DATE" > "$S/home/$f"
done
for r in dirty detached; do
  git -C "$C3/$r" config user.name Fixture; git -C "$C3/$r" config user.email fixture@example.com
done
# A repository whose hooks run: pre-commit leaves a file, commit-msg prints a line and refuses
# a message that says "reject" (simple-git's error text is stdout, then stderr).
fixgit init -q -b main "$C3/hooks"
( cd "$C3/hooks"
  git config user.name Fixture; git config user.email fixture@example.com
  printf 'base\n' > base.txt; fixgit add -A && fixgit commit -qm base
  printf '#!/bin/sh\necho pre-commit ran > hook-ran.txt\n' > .git/hooks/pre-commit
  printf '#!/bin/sh\necho checking message\nif grep -q reject "$1"; then echo "commit-msg: refused" >&2; exit 1; fi\n' > .git/hooks/commit-msg
  chmod +x .git/hooks/pre-commit .git/hooks/commit-msg
  printf 'change\n' > change.txt )
sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${W3C}01', '${P3B}01', '$C3/dirty', 'main', 'dirty', 'worktree', 1789000000010, null),
  ('${W3C}02', '${P3B}01', '$C3/detached', null, 'detached', 'worktree', 1789000000011, null),
  ('${W3C}03', '${P3B}01', '$C3/plain', null, 'plain folder', 'worktree', 1789000000012, null),
  ('${W3C}04', '${P3B}01', '$C3/hooks', 'main', 'hooks', 'worktree', 1789000000013, null);
SQL
# Wave 3d, first part: pushes and fetches against a bare origin in the scratch folder. A push
# that publishes a branch, a plain push, one a pre-push hook refuses, one the remote rejects
# (not a fast-forward), a detached HEAD, a repository with no remote, and one whose origin is
# an https URL: its pushes go to the bare origin (pushInsteadOf), its credential comes from a
# helper the scratch home's git config scopes to that host, and its pre-push hook writes what
# it sees of git's environment into the worktree, so both hosts' are compared. A branch made
# on the origin after the clones is there to fetch.
D3="$S/g3d"
W3D=3d000000-0000-4000-8000-0000000000
DEMO_URL=https://git.example.test/acme/demo.git
rm -rf "$D3"; mkdir -p "$D3"
git init -q --bare -b main "$D3/origin.git"
fixgit init -q -b main "$D3/seed"
( cd "$D3/seed"
  printf 'base\n' > base.txt; fixgit add -A && fixgit commit -qm base
  printf 'second\n' > second.txt; fixgit add -A && fixgit commit -qm second
  git push -q "$D3/origin.git" main )
rm -rf "$D3/seed"
for r in publish tracked refused rejected detached https fetcher; do
  fixgit clone -q "$D3/origin.git" "$D3/$r" >/dev/null 2>&1
  git -C "$D3/$r" config user.name Fixture; git -C "$D3/$r" config user.email fixture@example.com
done
( cd "$D3/publish"; git checkout -q -b ws-branch origin/main
  printf 'ws\n' > ws.txt; fixgit add -A && fixgit commit -qm ws )
( cd "$D3/tracked"; printf 'more\n' > more.txt; fixgit add -A && fixgit commit -qm more )
( cd "$D3/refused"; printf 'x\n' > x.txt; fixgit add -A && fixgit commit -qm x
  printf '#!/bin/sh\necho "pre-push: refused" >&2\nexit 1\n' > .git/hooks/pre-push; chmod +x .git/hooks/pre-push )
( cd "$D3/rejected"; git reset -q --hard HEAD~1
  printf 'other\n' > other.txt; fixgit add -A && fixgit commit -qm diverge )
git -C "$D3/detached" checkout -q --detach
fixgit init -q -b main "$D3/no-remote"
( cd "$D3/no-remote"; printf 'n\n' > n.txt; fixgit add -A && fixgit commit -qm n )
( cd "$D3/https"; git remote set-url origin "$DEMO_URL"
  git config "url.$D3/origin.git.pushInsteadOf" "$DEMO_URL"
  printf 'h\n' > h.txt; fixgit add -A && fixgit commit -qm h
  cat > .git/hooks/pre-push <<'HOOK'
#!/bin/sh
{
  for k in GIT_TERMINAL_PROMPT GIT_OPTIONAL_LOCKS LC_ALL HOME SHELL PATH GIT_AUTHOR_DATE; do
    printf '%s=%s\n' "$k" "$(printenv "$k")"
  done
  for k in HOST_SERVICE_SECRET AUTH_TOKEN BROWSER_BRIDGE_SECRET; do
    if [ -n "$(printenv "$k")" ]; then echo "$k is set"; else echo "$k is not set"; fi
  done
  echo "askpass username: $("$GIT_ASKPASS" 'Username for x')"
  echo "askpass password: $("$GIT_ASKPASS" 'Password for x')"
} > hook-env.txt
HOOK
  chmod +x .git/hooks/pre-push )
git -C "$D3/origin.git" branch late main
# An empty helper first drops the system's (macOS: osxkeychain), so no git in the recording
# reads or erases the owner's own credentials.
printf '[credential]\n\thelper =\n[credential "https://git.example.test"]\n\thelper = "!f() { echo username=fixture; echo password=fixture-token; }; f"\n' > "$S/home/.gitconfig"
sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${W3D}01', '${P3B}01', '$D3/publish', 'ws-branch', 'publish', 'worktree', 1789000000020, null),
  ('${W3D}02', '${P3B}01', '$D3/tracked', 'main', 'tracked', 'worktree', 1789000000021, null),
  ('${W3D}03', '${P3B}01', '$D3/refused', 'main', 'refused', 'worktree', 1789000000022, null),
  ('${W3D}04', '${P3B}01', '$D3/rejected', 'main', 'rejected', 'worktree', 1789000000023, null),
  ('${W3D}05', '${P3B}01', '$D3/detached', null, 'detached', 'worktree', 1789000000024, null),
  ('${W3D}06', '${P3B}01', '$D3/no-remote', 'main', 'no remote', 'worktree', 1789000000025, null),
  ('${W3D}07', '${P3B}01', '$D3/https', 'main', 'https', 'worktree', 1789000000026, null),
  ('${W3D}08', '${P3B}01', '$D3/fetcher', 'main', 'fetcher', 'worktree', 1789000000027, null);
SQL
# Wave 3d, second part: branch checkouts and renames. `clean` is a clone of a bare origin with
# a local branch, a tracked one and one origin made after the clone, and a second worktree
# (`held`) that holds a branch. `dirty` has an untracked file, `lost-origin` an origin that is
# gone, `broken` names a branch but holds no repository, `rename` sits on a branch that was
# never pushed, and `solo` has no remote.
E3="$S/g3d2"
W3E=3d200000-0000-4000-8000-0000000000
rm -rf "$E3"; mkdir -p "$E3/broken"
git init -q --bare -b main "$E3/origin.git"
fixgit init -q -b main "$E3/seed"
( cd "$E3/seed"
  printf 'base\n' > base.txt; fixgit add -A && fixgit commit -qm base
  git push -q "$E3/origin.git" main main:remote-only )
rm -rf "$E3/seed"
for r in clean dirty lost-origin rename; do
  fixgit clone -q "$E3/origin.git" "$E3/$r" >/dev/null 2>&1
  git -C "$E3/$r" branch -q local
done
git -C "$E3/clean" worktree add -q -b held-branch "$E3/held" >/dev/null 2>&1
printf 'loose\n' > "$E3/dirty/untracked.txt"
git -C "$E3/lost-origin" remote set-url origin "$E3/no-such-origin.git"
git -C "$E3/rename" checkout -q -b draft
fixgit init -q -b main "$E3/solo"
( cd "$E3/solo"; printf 's\n' > s.txt; fixgit add -A && fixgit commit -qm s; git branch -q draft )
git -C "$E3/origin.git" branch late main
sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${W3E}01', '${P3B}01', '$E3/clean', 'main', 'clean', 'worktree', 1789000000030, null),
  ('${W3E}02', '${P3B}01', '$E3/dirty', 'main', 'dirty', 'worktree', 1789000000031, null),
  ('${W3E}03', '${P3B}01', '$E3/lost-origin', 'main', 'lost origin', 'worktree', 1789000000032, null),
  ('${W3E}04', '${P3B}01', '$E3/broken', 'main', 'broken', 'worktree', 1789000000033, null),
  ('${W3E}05', '${P3B}01', '$E3/held', 'held-branch', 'held', 'worktree', 1789000000034, null),
  ('${W3E}06', '${P3B}01', '$E3/rename', 'draft', 'rename', 'worktree', 1789000000035, null),
  ('${W3E}07', '${P3B}01', '$E3/solo', 'main', 'solo', 'worktree', 1789000000036, null);
SQL
# Wave 3e, first part: projects made from nothing, from a folder as it is, and by import, and
# git started in a project opened as a plain folder. `new` holds what the empty mode makes,
# `repo` has a GitHub `origin` and another remote, `unborn` has no commit, `nested/repo/sub`
# is a folder inside a repository, `live` and `deleted` are folders a project has already.
# The commits both hosts make here carry the fixed dates (replay-waves.sh) and this author.
F3="$S/g3e"
P3E=3e000000-0000-4000-8000-0000000000
rm -rf "$F3"; mkdir -p "$F3/new" "$F3/plain" "$F3/import-plain" "$F3/init-plain" "$F3/live" "$F3/deleted" "$F3/init-inner/x"
printf 'f\n' > "$F3/a-file"
for d in plain import-plain init-plain; do printf '%s\n' "$d" > "$F3/$d/$d.txt"; done
for r in repo nested/repo init-repo init-inner; do
  fixgit init -q -b main "$F3/$r"
  ( cd "$F3/$r"; printf 'r\n' > r.txt; fixgit add r.txt && fixgit commit -qm r )
done
mkdir -p "$F3/nested/repo/sub"
git -C "$F3/repo" remote add upstream https://github.com/acme/up.git
git -C "$F3/repo" remote add origin git@github.com:Acme/Demo.git
git init -q -b main "$F3/unborn"
# Repositories under `noident` have no author name, so their first commit fails: the
# original then answers what it would have after Rust's own try.
mkdir -p "$F3/noident/in-place" "$F3/noident/init-me"
ln -s "$F3/new" "$F3/link-new"
printf '[user]\n\tname = Fixture\n\temail = fixture@example.com\n[includeIf "gitdir:%s/noident/"]\n\tpath = %s/noident.gitconfig\n' "$F3" "$S/home" >> "$S/home/.gitconfig"
printf '[user]\n\tname =\n' > "$S/home/noident.gitconfig"
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, name, created_at, updated_at, deleted_at) values
  ('${P3E}01', '$F3/init-plain', 'init plain', 1789000000040, 1789000000040, null),
  ('${P3E}02', '$F3/init-repo', 'init repo', 1789000000041, 1789000000041, null),
  ('${P3E}03', '$F3/init-inner/x', 'init inner', 1789000000042, 1789000000042, null),
  ('${P3E}04', '$F3/gone', 'gone', 1789000000043, 1789000000043, null),
  ('${P3E}05', '$F3/deleted', 'deleted', 1789000000044, 1789000000044, $DELETED_AT),
  ('${P3E}06', '$F3/live', 'live', 1789000000045, 1789000000045, null),
  ('${P3E}07', '$F3/noident/init-me', 'no author', 1789000000052, 1789000000052, null);
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${P3E}11', '${P3E}01', '$F3/init-plain', null, 'later', 'local', 1789000000047, null),
  ('${P3E}12', '${P3E}01', '$F3/init-plain', null, 'earlier', 'local', 1789000000046, null),
  ('${P3E}13', '${P3E}01', '$F3/init-plain', 'named', 'has a branch', 'local', 1789000000048, null),
  ('${P3E}14', '${P3E}01', '$F3/init-plain-wt', null, 'worktree', 'worktree', 1789000000049, null),
  ('${P3E}15', '${P3E}01', '$F3/init-plain', null, 'archived', 'local', 1789000000050, 1789000000051);
SQL
# Wave 3e, second part: projects cloned from a remote or made from a template, and projects set
# up from another host's coordinates. `remotes` holds bare repositories that two URL prefixes
# reach through `insteadOf` in the scratch home's git config: `git@github.com:organon-fixture/`
# (a GitHub URL over ssh, so no credential is looked up) and `https://git.example.test/templates/`
# (a template URL, and its `http:` form; the helper above answers its credential). Nothing
# reaches the network. `link-new` is a symlink to `new`.
# `taken` has the folders a clone and a template would make, `noident` has no author name (its
# first commit fails), and the projects are one set up already, a deleted one, one to move with
# its local workspaces, and one that has a folder another project asks for.
G2="$S/g3e2"
P3F=3e200000-0000-4000-8000-0000000000
W3F=3e210000-0000-4000-8000-0000000000
rm -rf "$G2"
mkdir -p "$G2/remotes/organon-fixture" "$G2/remotes/templates" "$G2/new" "$G2/taken/demo" \
  "$G2/taken/From-Template" "$G2/noident" "$G2/setup-existing/demo" "$G2/gh-repo/sub"
printf 'f\n' > "$G2/a-file"
fixgit init -q -b main "$G2/seed"
( cd "$G2/seed"
  printf 'one\n' > one.txt; fixgit add -A && fixgit commit -qm one
  mkdir src; printf 'two\n' > src/two.txt; fixgit add -A && fixgit commit -qm two )
git clone -q --bare "$G2/seed" "$G2/remotes/organon-fixture/demo.git"
git clone -q --bare "$G2/seed" "$G2/remotes/templates/basic.git"
git init -q --bare -b main "$G2/remotes/organon-fixture/empty.git"
git init -q --bare -b main "$G2/remotes/templates/empty.git"
rm -rf "$G2/seed"
for r in relocate-from relocate-to owned gh-repo import-me; do
  fixgit init -q -b main "$G2/$r"
  ( cd "$G2/$r"; printf '%s\n' "$r" > r.txt; fixgit add r.txt && fixgit commit -qm r )
done
git -C "$G2/gh-repo" remote add upstream https://github.com/organon-fixture/other.git
git -C "$G2/gh-repo" remote add origin git@github.com:Organon-Fixture/Demo.git
git init -q -b main "$G2/import-unborn"
ln -s "$G2/new" "$G2/link-new"
printf '[url "file://%s/remotes/organon-fixture/"]\n\tinsteadOf = git@github.com:organon-fixture/\n[url "file://%s/remotes/templates/"]\n\tinsteadOf = https://git.example.test/templates/\n\tinsteadOf = http://git.example.test/templates/\n[includeIf "gitdir:%s/noident/"]\n\tpath = %s/noident.gitconfig\n' \
  "$G2" "$G2" "$G2" "$S/home" >> "$S/home/.gitconfig"
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, name, created_at, updated_at, deleted_at) values
  ('${P3F}01', '$G2/setup-existing/demo', 'set up already', 1789000000060, 1789000000060, null),
  ('${P3F}02', '$G2/deleted-demo', 'deleted', 1789000000061, 1789000000061, $DELETED_AT),
  ('${P3F}03', '$G2/relocate-from', 'to move', 1789000000062, 1789000000062, null),
  ('${P3F}04', '$G2/owned', 'owner', 1789000000063, 1789000000063, null);
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at) values
  ('${W3F}01', '${P3F}03', '$G2/relocate-from', 'main', 'later', 'local', 1789000000065, null),
  ('${W3F}02', '${P3F}03', '$G2/relocate-from', 'main', 'earlier', 'local', 1789000000064, null),
  ('${W3F}03', '${P3F}03', '$G2/relocate-to', 'main', 'there already', 'local', 1789000000066, null),
  ('${W3F}04', '${P3F}03', '$G2/relocate-from', 'main', 'archived', 'local', 1789000000067, 1789000000068),
  ('${W3F}05', '${P3F}03', '$G2/relocate-from-wt', 'wt', 'worktree', 'worktree', 1789000000069, null);
SQL
# Wave 3e, third part: projects restored. `restore-me` was deleted a day ago with a local
# workspace, a worktree that is still there, one whose folder is gone, and one archived before;
# `taken` was deleted and another live project has its folder now; `live` is not deleted.
G3="$S/g3e3"
P3G=3e300000-0000-4000-8000-0000000000
rm -rf "$G3"; mkdir -p "$G3/restore-me" "$G3/restore-me-wt" "$G3/taken" "$G3/live"
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, name, created_at, updated_at, deleted_at, deleted_by_user_id) values
  ('${P3G}01', '$G3/restore-me', 'restore me', 1789000000070, 1789000000070, $DELETED_AT, 'user-1'),
  ('${P3G}02', '$G3/taken', 'taken', 1789000000071, 1789000000071, $DELETED_AT, null),
  ('${P3G}03', '$G3/taken', 'has it now', 1789000000072, 1789000000072, null, null),
  ('${P3G}04', '$G3/live', 'live', 1789000000073, 1789000000073, null, null);
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at, archived_at, archive_reason) values
  ('${P3G}11', '${P3G}01', '$G3/restore-me', 'main', 'local', 'local', 1789000000074, $DELETED_AT, 'deleted'),
  ('${P3G}12', '${P3G}01', '$G3/restore-me-wt', 'wt', 'there', 'worktree', 1789000000075, $DELETED_AT, 'deleted'),
  ('${P3G}13', '${P3G}01', '$G3/gone', 'gone', 'gone', 'worktree', 1789000000076, $DELETED_AT, 'deleted'),
  ('${P3G}14', '${P3G}01', '$G3/restore-me-wt', 'old', 'earlier', 'worktree', 1789000000077, 1789000000000, 'merged');
SQL
# Wave 5-1: pull request links. Repositories whose remotes name GitHub (one also a fork, one
# not ASCII), one without a GitHub remote and a missing one; pull request rows stamped by
# several projects, cased differently, on GitLab; workspaces linked to them. The workspaces
# have no project and no folder, so the original's pull request sweep never touches them, and
# the projects have no live workspace, so it never refreshes them from GitHub.
G5="$S/g5a"
P51=5a100000-0000-4000-8000-0000000000
rm -rf "$G5"; mkdir -p "$G5"
for r in origin-repo fork-repo plain-repo odd-repo; do git init -q "$G5/$r"; done
for r in origin-repo fork-repo; do
  git -C "$G5/$r" remote add origin git@github.com:Acme-Fix/Widget.git
  git -C "$G5/$r" remote add fork https://github.com/Someone/Widget-Fork
done
git -C "$G5/plain-repo" remote add origin https://example.test/plain.git
git -C "$G5/odd-repo" remote add origin 'https://github.com/Äcme/Wídget'
N=$G5/none
sqlite3 "$S/data/host.db" <<SQL
insert into projects (id, repo_path, remote_name, name, created_at, updated_at, deleted_at) values
  ('${P51}01', '$G5/origin-repo', null, 'g5 origin', 1789000000080, 1789000000080, null),
  ('${P51}02', '$G5/fork-repo', 'fork', 'g5 fork', 1789000000080, 1789000000080, null),
  ('${P51}03', '$G5/plain-repo', null, 'g5 plain', 1789000000080, 1789000000080, null),
  ('${P51}04', '$G5/missing', null, 'g5 missing', 1789000000080, 1789000000080, null),
  ('${P51}05', '$G5/origin-repo', null, 'g5 deleted', 1789000000080, 1789000000080, $DELETED_AT),
  ('${P51}06', '$G5/fork-repo', 'gone', 'g5 gone remote', 1789000000080, 1789000000080, null),
  ('${P51}07', '$G5/odd-repo', null, 'g5 odd', 1789000000080, 1789000000080, null);
insert into pull_requests (id, project_id, repo_provider, repo_owner, repo_name, pr_number, url, title,
  state, is_draft, head_branch, head_sha, review_decision, checks_status, merged_at, created_at, updated_at) values
  ('${P51}21', '${P51}03', 'github', 'acme-fix', 'WIDGET', 7, 'https://github.com/acme-fix/WIDGET/pull/7', 'seven', 'open', 0, 'f7', 'a7', null, 'pending', null, 1789000000000, 1789000000001),
  ('${P51}22', '${P51}01', 'github', 'Acme-Fix', 'Widget', 7, 'https://github.com/Acme-Fix/Widget/pull/7', 'seven too', 'draft', 1, 'f7', 'b7', 'changes_requested', 'success', null, 1789000000000, 1789000000002),
  ('${P51}23', '${P51}02', 'github', 'Someone', 'Widget-Fork', 7, 'https://github.com/Someone/Widget-Fork/pull/7', 'fork seven', 'open', 0, 'f7', 'c7', null, 'none', null, 1789000000000, 1789000000003),
  ('${P51}24', '${P51}03', 'github', 'other', 'plain', 9, 'https://github.com/other/plain/pull/9', 'nine', 'closed', 0, 'f9', 'd9', null, 'none', null, 1789000000000, 1789000000004),
  ('${P51}25', '${P51}04', 'github', 'x', 'y', 3, 'https://github.com/x/y/pull/3', 'three', 'merged', 1, 'f3', 'e3', 'approved', 'failure', 1789000000900, 1789000000000, 1789000000005),
  ('${P51}26', '${P51}01', 'github', 'Acme-Fix', 'Widget', 8, 'https://github.com/Acme-Fix/Widget/pull/8', 'eight', 'weird', 2, 'f8', 'f8', 'nope', 'odd', null, 1789000000000, 1789000000006),
  ('${P51}27', '${P51}01', 'gitlab', 'Acme-Fix', 'Widget', 7, 'https://gitlab.example.test/7', 'lab', 'open', 0, 'f7', 'g7', null, 'none', null, 1789000000000, 1789000000007),
  ('${P51}28', '${P51}07', 'github', 'äcme', 'wídget', 7, 'https://github.com/äcme/wídget/pull/7', 'odd', 'open', 0, 'f7', 'h7', null, 'none', null, 1789000000000, 1789000000008);
insert into workspaces (id, project_id, worktree_path, branch, name, type, pull_request_id, created_at, updated_at, last_activity_at, archived_at) values
  ('${P51}31', null, '$N/31', 'f7', 'lower seven', 'worktree', '${P51}21', 1789000000000, 1789000000000, 1789000000500, null),
  ('${P51}32', null, '$N/32', 'f7', 'seven', 'worktree', '${P51}22', 1789000000001, 1789000000600, null, null),
  ('${P51}33', null, '$N/33', 'f7', 'archived seven', 'worktree', '${P51}22', 1789000000002, 1789000000000, 1789000000999, 1789000000700),
  ('${P51}34', null, '$N/34', 'f7', 'fork seven', 'worktree', '${P51}23', 1789000000003, 1789000000100, null, null),
  ('${P51}35', null, '$N/35', 'f9', 'nine', 'worktree', '${P51}24', 1789000000004, 1789000000100, null, null),
  ('${P51}36', null, '$N/36', 'f3', 'three', 'worktree', '${P51}25', 1789000000005, 1789000000100, null, null),
  ('${P51}37', null, '$N/37', 'f0', 'no link', 'worktree', null, 1789000000006, 1789000000100, null, null),
  ('${P51}38', null, '$N/38', 'f8', 'eight early', 'worktree', '${P51}26', 1789000000010, 1789000000000, 1789000000300, null),
  ('${P51}39', null, '$N/39', 'f8', 'eight late', 'worktree', '${P51}26', 1789000000020, 1789000000300, null, null),
  ('${P51}3a', null, '$N/3a', 'f7', 'odd seven', 'worktree', '${P51}28', 1789000000030, 1789000000100, null, null);
insert into workspace_pull_requests (workspace_id, pull_request_id, linked_at) values
  ('${P51}36', '${P51}25', 100), ('${P51}36', '${P51}26', 300), ('${P51}36', '${P51}21', 200),
  ('${P51}37', '${P51}22', 400), ('${P51}37', '${P51}23', 400), ('${P51}37', '${P51}24', 50),
  ('${P51}31', '${P51}21', 10);
SQL
# Wave 5-4b: repositories whose GitHub names pick what the gh stand-in answers for their
# contributors and pull request rows (below). No workspaces, so no sweep of the original reaches them.
G54="$S/g54"
P54=54b00000-0000-4000-8000-0000000000
rm -rf "$G54"; mkdir -p "$G54"
i=0
for r in people bots empty plain-text object deep rows rows-paged rows-oddtime rows-none; do
  i=$((i + 1))
  git init -q "$G54/$r"
  git -C "$G54/$r" remote add origin "https://github.com/Fixture/$r.git"
  printf "insert into projects (id, repo_path, name, created_at, updated_at) values ('%s%02d', '%s', 'g54 %s', 1789000000090, 1789000000090);\n" "$P54" "$i" "$G54/$r" "$r"
done | sqlite3 "$S/data/host.db"
# Wave 6-1: stored checks of every shape, and MCP servers set up for Claude and Codex in the home
# folder, a repository and a folder inside it.
P61=61000000-0000-4000-8000-0000000000
G61="$S/g61"
rm -rf "$G61"; mkdir -p "$G61/repo/web/.codex" "$G61/repo/.codex" "$S/home/.codex"
git init -q "$G61/repo"
git -C "$G61/repo" worktree list > /dev/null
mkdir -p "$G61/wt/.codex"; printf 'gitdir: %s/repo/.git/worktrees/wt\n' "$G61" > "$G61/wt/.git"
cat > "$S/home/.claude.json" <<JSON
{"mcpServers": {"mine": {"command": "x"}, "off": {"url": "https://off.test", "disabled": true}, "ünï": {"type": "ws", "url": ""}, "odd": 5},
 "projects": {"$G61/repo/web": {"mcpServers": {"here": {"type": "sse", "url": "https://here.test"}, "Mine": {}},
   "disabledMcpServers": ["here", 5], "disabledMcpjsonServers": ["shared"]}}}
JSON
echo '{"mcpServers": {"shared": {"command": "x"}, "near": {"command": "far"}}}' > "$G61/repo/.mcp.json"
echo '{"mcpServers": {"near": {"url": "https://near.test", "enabled": false}}}' > "$G61/repo/web/.mcp.json"
echo '{oops' > "$G61/wt/.mcp.json"
cat > "$S/home/.codex/config.toml" <<TOML
[mcp_servers.docs]
url = "https://docs.test"
[mcp_servers.docs.env]
url = "not the server's"
[ mcp_servers."two words" ]
enabled = false
[projects."$G61/repo"]
trust_level = "trusted"
TOML
printf "[mcp_servers.shared]\r\nurl = 'https://codex.test'\r\n" > "$G61/repo/.codex/config.toml"
printf '[mcp_servers.inner]\ncommand = "x"\n' > "$G61/repo/web/.codex/config.toml"
printf '[mcp_servers.linked]\ncommand = "x"\n' > "$G61/wt/.codex/config.toml"
sqlite3 "$S/data/host.db" <<SQL
insert into workspaces (id, project_id, worktree_path, branch, name, type, created_at) values
  ('${P61}01', null, '$G61/repo', 'main', 'g61 repo', 'worktree', 1789000000100),
  ('${P61}02', null, '$G61/repo/web', 'main', 'g61 inside', 'worktree', 1789000000101),
  ('${P61}03', null, '$G61/wt', 'main', 'g61 worktree', 'worktree', 1789000000102),
  ('${P61}04', null, '$G61/gone', 'main', 'g61 gone', 'worktree', 1789000000103);
update pull_requests set checks_json = '[{"name":"ci","status":"completed","conclusion":"failure","url":"https://github.com/x/y/actions/runs/1/job/77","startedAt":"2026-01-01T00:00:00Z","completedAt":null,"extra":1},{"status":"queued"}]' where id = '${P51}25';
update pull_requests set checks_json = '{oops' where id = '${P51}26';
update pull_requests set checks_json = '{"a":1}' where id = '${P51}24';
update pull_requests set checks_json = '[null]' where id = '${P51}23';
SQL
# Wave 5, second part: a stand-in for gh, first on the login shell's PATH (.zshrc and
# .bash_profile run after macOS's path_helper), so neither host reaches GitHub. It answers
# `api user` and `issue view <n>`, one shape per issue number, and fails everything else as
# the real gh does with no account in the scratch home.
mkdir -p "$S/bin"
cat > "$S/bin/gh" <<'GH'
#!/bin/sh
if [ "$1 $2 $3 $4" = "api user --jq .login" ]; then echo fixture-login; exit 0; fi
case "$1 $2 $3 $4 $5 $6" in
  "api --method GET user/repos -f affiliation="*)
    if [ "${12}" = page=1 ]; then
      printf '['; i=1
      while [ $i -lt 100 ]; do printf '{"full_name":"Fixture/r%s","clone_url":"https://github.com/Fixture/r%s.git"},' $i $i; i=$((i + 1)); done
      echo '{"full_name":"Fixture/last","clone_url":"https://github.com/Fixture/last.git"}]'
    else
      echo '[{"full_name":"Fixture/second-page","clone_url":"https://github.com/Fixture/second-page.git"}]'
    fi
    exit 0 ;;
  "api repos/"*"/contributors -X GET -f per_page=100")
    case "$2" in
      repos/Fixture/people/*) echo '[{"login":"ann","type":"User","id":1},{"login":"bo","type":"User"},{"login":"cy"}]' ;;
      repos/Fixture/bots/*) echo '[{"login":"dependabot[bot]","type":"Bot"},{"login":"dee","type":"User"}]' ;;
      repos/Fixture/empty/*) ;;
      repos/Fixture/plain-text/*) echo 'not json at all' ;;
      repos/Fixture/object/*) echo '{"message":"Moved"}' ;;
      repos/Fixture/deep/*) echo '[1,' ;;
      repos/Acme-Fix/Widget/*) echo '[{"login":"octo","type":"User"}]' ;;
      *) echo "gh: HTTP 404: Not Found (https://api.github.com/$2)" >&2; exit 1 ;;
    esac
    exit 0 ;;
esac
if [ "$1 $2 $3 $5 $7" = "api graphql -f -f -f" ]; then
  # Pull request rows (getPullRequestRowDetails): one answer per repository, whatever numbers.
  run='{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://ci.test/1","startedAt":"2026-01-01T00:00:00Z","completedAt":"2026-01-01T00:01:00Z"}'
  case "$8 ${10:-}" in
    "name=rows ") echo '{"data":{"repository":{"pr7":{"number":7,"additions":12,"deletions":3,"headRefName":"feat/seven","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":"c9"},"nodes":['"$run"',{"__typename":"StatusContext","context":"deploy","state":"PENDING","targetUrl":null,"createdAt":"2026-01-01T00:00:00Z"},null,{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci.test/2","startedAt":"2026-01-02T00:00:00.5Z","completedAt":null},{"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"CANCELLED"},{"__typename":"StatusContext","context":"old","state":"ERROR","createdAt":""}]}}},"pr8":null,"pr9":{"number":9,"statusCheckRollup":null},"pr5":{"number":5,"additions":0,"deletions":0,"headRefName":"main","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"__typename":"CheckRun","name":"skip","status":"COMPLETED","conclusion":"NEUTRAL"}]}}}}}}' ;;
    "name=rows-paged ") echo '{"data":{"repository":{"pr1":{"number":1,"additions":1,"deletions":1,"headRefName":"p","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":true,"endCursor":"c1"},"nodes":['"$run"']}}}}}}' ;;
    "name=rows-paged cursor1=c1") echo '{"data":{"repository":{"pr1":{"number":1,"additions":1,"deletions":1,"headRefName":"p","statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":"c2"},"nodes":[{"__typename":"CheckRun","name":"ci","status":"IN_PROGRESS","startedAt":"2026-01-03T00:00:00Z"}]}}}}}}' ;;
    "name=rows-oddtime ") echo '{"data":{"repository":{"pr1":{"number":1,"statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"__typename":"CheckRun","name":"ci","status":"QUEUED","completedAt":"2026-02-30T00:00:00Z"},{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","completedAt":"2026-03-01T00:00:00Z"}]}}}}}}' ;;
    "name=rows-none ") echo '{"data":{"repository":null}}' ;;
    *) echo "gh: not available in the recording" >&2; exit 1 ;;
  esac
  exit 0
fi
if [ "$1 $2 $3 $4 $5 $7 $9 ${11} ${13}" = "api -X GET search/issues -f -F -F -f -f" ]; then
  # Issue search (searchGitHubIssues): by words in the query; anything else echoes what it got.
  q=${6#q=}
  one='"html_url":"https://github.com/Fixture/people/issues'
  pr='"pull_request":{"merged_at":null}'
  case "$q" in
    *is:pr*fixes*) echo '{"total_count":5,"items":[{"number":1,"title":"Merged fix","html_url":"https://github.com/Fixture/people/pull/1","state":"closed","pull_request":{"merged_at":"2026-01-05T00:00:00Z"},"user":{"login":"ann"},"updated_at":"2026-01-05T00:00:00Z","repository_url":"https://api.github.com/repos/Fixture/people"},{"number":4,"title":"Draft fix","html_url":"https://github.com/Fixture/bots/pull/4","state":"open","draft":true,'"$pr"',"user":null,"updated_at":"2026-01-07T00:00:00Z","repository_url":"https://api.github.com/repos/fixture/BOTS"},{"number":5,"title":"Closed fix","html_url":"https://github.com/Fixture/people/pull/5","state":"CLOSED",'"$pr"',"repository_url":"https://api.github.com/repos/Fixture/people/"},{"number":6,"title":"An issue","html_url":"https://github.com/Fixture/people/issues/6","state":"open","repository_url":"https://api.github.com/repos/Fixture/people"},{"number":8,"title":"Elsewhere","html_url":"https://github.com/Other/x/pull/8","state":"open",'"$pr"',"repository_url":"https://api.github.com/repos/Other/x"}]}' ;;
    *is:pr*lots*) echo '{"total_count":5000,"items":[]}' ;;
    *is:pr*) printf '{"total_count":1,"items":[{"number":3,"title":"%s | %s | %s | %s","html_url":"https://github.com/Fixture/people/pull/3","state":"open",%s,"repository_url":"https://api.github.com/repos/Fixture/people"}]}\n' "$q" "$8" "${10}" "$(pwd)" "$pr" ;;
    *crash*) echo '{"total_count":4,"items":[{"number":1,"title":"Crash on start",'"$one"'/1","state":"OPEN","user":{"login":"ann"},"updated_at":"2026-01-01T00:00:00Z","repository_url":"https://api.github.com/repos/Fixture/people"},{"number":2,"title":"Fix crash","html_url":"https://github.com/Fixture/people/pull/2","state":"open","pull_request":{"url":"x"},"updated_at":"2026-01-09T00:00:00Z","repository_url":"https://api.github.com/repos/Fixture/people"},{"number":5,"title":"Bot crash","html_url":"https://github.com/Fixture/bots/issues/5","state":"closed","user":null,"pull_request":null,"updated_at":"2026-01-03T00:00:00Z","repository_url":"https://api.github.com/repos/fixture/BOTS/"},{"number":7,"title":"No time","html_url":"https://github.com/Fixture/bots/issues/7","state":"open","repository_url":"https://api.github.com/repos/Fixture/bots"}]}' ;;
    *many*) echo '{"total_count":100,"items":[]}' ;;
    *unicode*) echo '{"total_count":1,"items":[{"number":9,"title":"x","html_url":"u","state":"open","updated_at":"2026-01-0Ü"}]}' ;;
    *) printf '{"total_count":1,"items":[{"number":3,"title":"%s | %s | %s | %s",%s/3","state":"open","repository_url":"https://api.github.com/repos/Fixture/people"}]}\n' "$q" "$8" "${10}" "$(pwd)" "$one" ;;
  esac
  exit 0
fi
if [ "$1 $2 $4 $6" = "pr view --repo --json" ]; then
  # Pull request lookups (searchPullRequests): one shape per number.
  repo=$5
  case "$3" in
    1) printf '%s\n' '{"number":1,"title":"One","url":"https://github.com/'"$repo"'/pull/1","state":"OPEN","isDraft":false,"author":{"login":"Ann"},"mergedAt":null,"updatedAt":"2026-01-04T00:00:00Z","statusCheckRollup":[{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://ci.test/1","startedAt":"2026-01-01T00:00:00Z","completedAt":"2026-01-01T00:01:00Z","workflowName":"CI"},{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci.test/2","startedAt":"2026-01-02T00:00:00Z","completedAt":"2026-01-02T00:01:00Z"},{"__typename":"CheckRun","name":"lint","status":"QUEUED","conclusion":"","startedAt":"0001-01-01T00:00:00Z","completedAt":"0001-01-01T00:00:00Z"},{"__typename":"StatusContext","context":"deploy","state":"PENDING","startedAt":"2026-01-01T00:00:00Z","targetUrl":""}],"reviewDecision":"APPROVED","reviewRequests":[{"slug":"core","name":"Core"},{"login":"cy"}],"latestReviews":[{"author":{"login":"bo"},"state":"APPROVED"}],"additions":12,"deletions":3,"headRefName":"feat/one"}' ;;
    2) printf '%s\n' '{"number":2,"title":"Two","url":"https://github.com/'"$repo"'/pull/2","state":"MERGED","isDraft":false,"author":{"login":"bo"},"mergedAt":"2026-01-03T00:00:00Z","updatedAt":"2026-01-03T00:00:00Z","statusCheckRollup":[],"reviewDecision":"","reviewRequests":[],"latestReviews":[],"additions":0,"deletions":7,"headRefName":"fix/two"}' ;;
    3) printf '%s\n' '{"number":3,"title":"Three","url":"https://github.com/'"$repo"'/pull/3","state":"CLOSED","author":null,"statusCheckRollup":null}' ;;
    6) printf '%s\n' '{"number":6,"title":"Six","url":"u6","state":"OPEN","author":{"login":"Ännä"},"updatedAt":"2026-01-06T00:00:00Z"}' ;;
    7) printf '%s\n' '{"number":7,"title":"Seven","url":"u7","state":"OPEN","statusCheckRollup":[{"__typename":"CheckRun","name":"ci","status":"QUEUED","completedAt":"2026-02-30T00:00:00Z"},{"__typename":"CheckRun","name":"ci","status":"COMPLETED","conclusion":"SUCCESS","completedAt":"2026-03-01T00:00:00Z"}]}' ;;
    *) echo "GraphQL: Could not resolve to a PullRequest with the number of $3. (repository.pullRequest)" >&2; exit 1 ;;
  esac
  exit 0
fi
if [ "$1 $2" != "issue view" ]; then echo "gh: not available in the recording" >&2; exit 1; fi
n=$3 repo=$5
case "$n" in
  1) echo "{\"number\":1,\"title\":\"One in $repo\",\"body\":\"Body\",\"url\":\"https://github.com/$repo/issues/1\",\"state\":\"OPEN\",\"author\":{\"login\":\"octo\",\"id\":\"U1\"},\"createdAt\":\"2026-01-01T00:00:00Z\",\"updatedAt\":\"2026-01-02T00:00:00Z\"}" ;;
  2) echo "{\"number\":2,\"title\":\"Two\",\"body\":null,\"url\":\"https://github.com/$repo/issues/2\",\"state\":\"CLOSED\"}" ;;
  3) echo "GraphQL: Could not resolve to an issue or pull request with the number of 3. (repository.issue)" >&2; exit 1 ;;
  4) echo '{"number":4,"url":"u","state":"OPEN"}' ;;
  5) echo 'not json' ;;
  6) echo '{"number":6,"title":"Six","url":"u","state":"OPEN","author":null}' ;;
  7) ;;
  8) exit 2 ;;
  9) printf '%s\n' '{"number":9,"title":"Ünïcode ✓ é","body":"line one\nline two 🚀","url":"u","state":"Open","author":{"login":"ghost"},"updatedAt":"2026-01-03T00:00:00Z"}' ;;
  12) echo "{\"number\":12,\"title\":\"A pull request\",\"url\":\"https://github.com/$repo/pull/12\",\"state\":\"OPEN\"}" ;;
  10) echo "warning: a newer gh is out" >&2; echo '{"number":10,"title":"Ten","url":"u","state":"MERGED"}' ;;
  *) echo "issue $n not found" >&2; exit 1 ;;
esac
GH
chmod +x "$S/bin/gh"
printf 'export PATH="%s:$PATH"\n' "$S/bin" > "$S/home/.zshrc"
printf 'export PATH="%s:$PATH"\n' "$S/bin" >> "$S/home/.bash_profile"
# Wave 6-5c: agent CLIs for `sessions.installedAgents`, after the system folders. Stand-ins
# for claude and opencode, a codex that is not executable, and Organon's own wrapper folders
# (the original provisions <home>/.organon/bin; .organon-dev/bin holds an agy), which do not
# count as installed.
mkdir -p "$S/agents-bin" "$S/home/.organon-dev/bin"
for b in "$S/agents-bin/claude" "$S/agents-bin/opencode" "$S/home/.organon-dev/bin/agy"; do
  printf '#!/bin/sh\nexit 1\n' > "$b"; chmod 755 "$b"
done
printf '#!/bin/sh\nexit 1\n' > "$S/agents-bin/codex"
AGENT_PATH="$S/home/.organon/bin:$S/home/.organon-dev/bin/:$S/agents-bin"
printf 'export PATH="$PATH:%s"\n' "$AGENT_PATH" >> "$S/home/.zshrc"
printf 'export PATH="$PATH:%s"\n' "$AGENT_PATH" >> "$S/home/.bash_profile"
# ripgrep walks folders on several threads, so the order of its matches varies between runs.
# One thread keeps it stable; both hosts read this file, so they still run rg the same way.
printf -- '--threads=1\n' > "$S/ripgreprc"

cat <<ENV
$GIT_ENV
export WORKSPACE_ID=$WORKSPACE_ID SECOND_WORKSPACE_ID=$SECOND_WORKSPACE_ID PROJECT_ID=$PROJECT_ID P3A=$P3A P3B=$P3B P3A_DIR=$P
export ARCHIVED_WORKSPACE_ID=$ARCHIVED_WORKSPACE_ID FIXTURE=$F G3C=$C3 W3C=$W3C FIXED_GIT_DATE=$FIXED_GIT_DATE
export G3D=$D3 W3D=$W3D G3D2=$E3 W3E=$W3E G3E=$F3 P3E=$P3E G3E2=$G2 P3F=$P3F W3F=$W3F G3E3=$G3 P3G=$P3G P51=$P51 P54=$P54 P61=$P61
export HOST_SERVICE_SECRET=\$(cat $S/secret) HOST_DB_PATH=$S/data/host.db
export RIPGREP_CONFIG_PATH=$S/ripgreprc RECORD_HOME=$S/home CONFIG_FIXTURE=$K
export WRITE_WORKSPACE_ID=$WRITE_WORKSPACE_ID WRITE_FIXTURE=$W WRITE_OUTSIDE=$O A_REVISION=$A_REVISION
# The front door needs HOME=$S/home too, the same HOME as the original.
ENV
