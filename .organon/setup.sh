#!/usr/bin/env bash
# Builds this workspace's CodeGraph index, so agents query symbols instead of
# reading whole files. Skipped on a machine without codegraph.
set -euo pipefail

if command -v codegraph >/dev/null 2>&1; then
	codegraph init --local-only --yes
else
	echo "codegraph is not installed; skipping the code index."
fi
