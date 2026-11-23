#!/bin/bash
# Prepares a scratch folder to record the original host-service from, then prints the
# environment the call files need.
#
#   app-rs/scripts/prepare-recording.sh <scratch-dir>
#
# - copies Organon's host database read-only (sqlite3 .backup) and seeds the copy with tags,
#   tag folders and one archived workspace, so the cases reach those paths;
# - builds a filesystem fixture: odd names for sorting, invalid UTF-8, binary data, symlinks;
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

GIT_ENV=$("$(dirname "$0")/make-git-fixture.sh" "$S")
# ripgrep walks folders on several threads, so the order of its matches varies between runs.
# One thread keeps it stable; both hosts read this file, so they still run rg the same way.
printf -- '--threads=1\n' > "$S/ripgreprc"

cat <<ENV
$GIT_ENV
export WORKSPACE_ID=$WORKSPACE_ID SECOND_WORKSPACE_ID=$SECOND_WORKSPACE_ID
export ARCHIVED_WORKSPACE_ID=$ARCHIVED_WORKSPACE_ID FIXTURE=$F
export HOST_SERVICE_SECRET=\$(cat $S/secret) HOST_DB_PATH=$S/data/host.db
export RIPGREP_CONFIG_PATH=$S/ripgreprc RECORD_HOME=$S/home
# The front door needs HOME=$S/home too, the same HOME as the original.
ENV
