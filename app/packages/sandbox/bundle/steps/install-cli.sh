#!/usr/bin/env bash
# Puts `organon` and its alias `organon` on PATH for everything in the box.
# The binary sync-assets staged is named by version; the links are what
# terminals and agents find.
set -euo pipefail
. /etc/organon/contract.sh

binary=""
for candidate in "${ORGANON_MEDIA_DIR}"/organon-*; do
	[ -f "${candidate}.hash" ] || continue
	if grep -qF "$(tr -d '\n\r' < "${candidate}.hash")" "${ORGANON_BUNDLE_DIR}/assets.tsv"; then
		binary="$candidate"
	fi
done
[ -n "$binary" ] || { echo "no organon binary of this bundle under ${ORGANON_MEDIA_DIR}" >&2; exit 1; }

chmod 0755 "$binary"
install -d /usr/local/bin
ln -sfn "$binary" /usr/local/bin/organon.tmp
mv -T /usr/local/bin/organon.tmp /usr/local/bin/organon
ln -sfn organon /usr/local/bin/organon.tmp
mv -T /usr/local/bin/organon.tmp /usr/local/bin/organon
