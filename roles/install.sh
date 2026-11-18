#!/usr/bin/env bash
# Installs the role agents (decision D-20) for Claude Code on this machine:
#   roles/agents/<role>.md            -> ~/.claude/agents/<role>.md
#   roles/settings/<role>.settings.json -> ~/.claude/roles/<role>.settings.json
# It overwrites only these files and leaves everything else in ~/.claude alone.
set -euo pipefail

src="$(cd "$(dirname "$0")" && pwd)"
claude_home="${CLAUDE_CONFIG_DIR:-$HOME/.claude}"
agents_dir="$claude_home/agents"
rules_dir="$claude_home/roles"

mkdir -p "$agents_dir" "$rules_dir"

install_file() {
	local from="$1" to="$2"
	if [[ -f "$to" ]] && cmp -s "$from" "$to"; then
		echo "unchanged  $to"
	else
		install -m 0644 "$from" "$to"
		echo "installed  $to"
	fi
}

for file in "$src"/agents/*.md; do
	install_file "$file" "$agents_dir/$(basename "$file")"
done

for file in "$src"/settings/*.settings.json; do
	# Refuse to install a rules file that is not valid JSON: Claude Code would ignore it.
	python3 -I -c 'import json, sys; json.load(open(sys.argv[1]))' "$file"
	install_file "$file" "$rules_dir/$(basename "$file")"
done
