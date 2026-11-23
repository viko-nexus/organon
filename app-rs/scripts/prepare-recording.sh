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
# - writes a random secret, and marks the folder as a scratch folder for the write harness.
# Nothing outside <scratch-dir> is written. Run run-original-host.sh next.
set -euo pipefail
S=$(mkdir -p "$1" && cd "$1" && pwd)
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

GIT_ENV=$("$(dirname "$0")/make-git-fixture.sh" "$S")
# ripgrep walks folders on several threads, so the order of its matches varies between runs.
# One thread keeps it stable; both hosts read this file, so they still run rg the same way.
printf -- '--threads=1\n' > "$S/ripgreprc"

cat <<ENV
$GIT_ENV
export WORKSPACE_ID=$WORKSPACE_ID SECOND_WORKSPACE_ID=$SECOND_WORKSPACE_ID
export ARCHIVED_WORKSPACE_ID=$ARCHIVED_WORKSPACE_ID FIXTURE=$F
export HOST_SERVICE_SECRET=\$(cat $S/secret) HOST_DB_PATH=$S/data/host.db
export RIPGREP_CONFIG_PATH=$S/ripgreprc RECORD_HOME=$S/home CONFIG_FIXTURE=$K
export WRITE_WORKSPACE_ID=$WRITE_WORKSPACE_ID WRITE_FIXTURE=$W WRITE_OUTSIDE=$O A_REVISION=$A_REVISION
# The front door needs HOME=$S/home too, the same HOME as the original.
ENV
