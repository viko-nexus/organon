# Login shells on a cloud workspace sandbox. The image ships no locale
# database; C.UTF-8 is built into glibc and keeps prompt glyphs rendering.
export LANG="${LANG:-C.UTF-8}" LC_ALL="${LC_ALL:-C.UTF-8}"
[ -f /etc/organon/contract.sh ] && . /etc/organon/contract.sh
export ORGANON_WORKSPACE_PATH="${ORGANON_WORKSPACE_DIR:-/workspace}"
export BROWSER=/usr/local/bin/google-chrome
export DISPLAY="${DISPLAY:-${ORGANON_DISPLAY:-:1}}"
# The desktop session's bus, written by organon-desktop-init once it is up.
[ -r "${ORGANON_RUN_DIR:-/run/organon}/desktop.env" ] && . "${ORGANON_RUN_DIR:-/run/organon}/desktop.env"
# The box's memory ceiling and CPUs, written by organon-boot from the cgroup.
[ -r "${ORGANON_RUN_DIR:-/run/organon}/resources.env" ] && . "${ORGANON_RUN_DIR:-/run/organon}/resources.env"
case ":$PATH:" in *":/usr/local/go/bin:"*) ;; *) export PATH="$PATH:/usr/local/go/bin" ;; esac
# The agent CLIs are pinned by the bundle (install-agent-clis); a self-update
# would drift from the pin and only prints a warning every session.
export DISABLE_AUTOUPDATER=1
