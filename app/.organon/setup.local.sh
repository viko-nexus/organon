#!/usr/bin/env bash
# Local-development setup: writes .env with fake credentials and per-workspace
# ports, and installs dependencies. The desktop app serves its own API, so no
# database, Docker or account is needed (decision D-15).
set -uo pipefail

ORGANON_SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$ORGANON_SCRIPT_DIR/.." && pwd)"

# shellcheck source=/dev/null
source "$ORGANON_SCRIPT_DIR/lib/common.sh"
# shellcheck source=/dev/null
source "$ORGANON_SCRIPT_DIR/lib/setup/steps.sh" # reuse allocate_port_base + helpers

cd "$ROOT_DIR" || exit 1

LOCAL_KV_TOKEN_VALUE="local_dev_token"

# Set by local_allocate_ports; consumed by .env writing.
LOCAL_DB_PROJECT=""
LOCAL_PG_PORT=""
LOCAL_NEON_PROXY_PORT=""
LOCAL_REDIS_PORT=""
LOCAL_SRH_PORT=""

sanitize_name() {
  echo "$1" | tr '[:upper:]' '[:lower:]' | sed 's/[^a-z0-9._-]/-/g; s/--*/-/g; s/^-//; s/-$//' | cut -c1-48
}

local_ensure_env() {
  echo "📂 Preparing .env..."
  if [ ! -f .env ]; then
    if [ ! -f .env.local.example ]; then
      error ".env.local.example not found in $ROOT_DIR"
      return 1
    fi
    cp .env.local.example .env
    success "Created .env from .env.local.example"
  else
    success ".env already exists — keeping its values; keys it lacks are seeded below"
  fi
  return 0
}

local_check_dependencies() {
  echo "🔍 Checking dependencies..."
  local missing=()
  command -v bun &> /dev/null || missing+=("bun (https://bun.sh)")
  command -v jq &> /dev/null || missing+=("jq (brew install jq)")
  if [ ${#missing[@]} -gt 0 ]; then
    error "Missing dependencies:"
    for dep in "${missing[@]}"; do echo "  - $dep"; done
    return 1
  fi
  success "All dependencies found"
  return 0
}

local_allocate_ports() {
  echo "🔌 Allocating per-workspace ports..."
  if ! allocate_port_base; then
    error "Port allocation failed"
    return 1
  fi
  local base="$ORGANON_PORT_BASE"
  # DB stack host ports live in the free tail of the 20-port window
  # (app ports use +0..+13).
  # +9 and +10 are retired app slots; +14 and +15 belong to the usercontent
  # and gate workers.
  LOCAL_PG_PORT=$((base + 9))
  LOCAL_NEON_PROXY_PORT=$((base + 10))
  LOCAL_REDIS_PORT=$((base + 16))
  LOCAL_SRH_PORT=$((base + 17))
  export LOCAL_PG_PORT LOCAL_NEON_PROXY_PORT
  export LOCAL_REDIS_PORT LOCAL_SRH_PORT
  # Export so migrate/seed (child bun processes) use these — an inherited env
  # var beats the .env file, so this overrides any stale DATABASE_URL.
  export DATABASE_URL="postgres://postgres:postgres@db.localtest.me:$LOCAL_NEON_PROXY_PORT/main"
  export DATABASE_URL_UNPOOLED="postgres://postgres:postgres@localhost:$LOCAL_PG_PORT/main"
  LOCAL_DB_PROJECT="organon-$(sanitize_name "${ORGANON_WORKSPACE_NAME:-$(basename "$PWD")}")"
  success "Base $base → pg=$LOCAL_PG_PORT proxy=$LOCAL_NEON_PROXY_PORT redis=$LOCAL_REDIS_PORT srh=$LOCAL_SRH_PORT (project $LOCAL_DB_PROJECT)"
  return 0
}




local_write_env() {
  echo "📝 Writing workspace .env (DB URLs + ports)..."
  if [ -z "${ORGANON_PORT_BASE:-}" ] || [ -z "$LOCAL_NEON_PROXY_PORT" ]; then
    error "Ports not allocated before writing .env"
    return 1
  fi

  local BASE="$ORGANON_PORT_BASE"
  local WEB_PORT=$((BASE))
  local API_PORT=$((BASE + 1))
  local MARKETING_PORT=$((BASE + 2))
  local ADMIN_PORT=$((BASE + 3))
  local DOCS_PORT=$((BASE + 4))
  local DESKTOP_VITE_PORT=$((BASE + 5))
  local DESKTOP_NOTIFICATIONS_PORT=$((BASE + 6))
  local STREAMS_PORT=$((BASE + 7))
  local STREAMS_INTERNAL_PORT=$((BASE + 8))
  local CODE_INSPECTOR_PORT=$((BASE + 11))
  local RELAY_PORT=$((BASE + 13))
  local USERCONTENT_DEV_PORT=$((BASE + 14))
  local SANDBOX_GATE_DEV_PORT=$((BASE + 15))
  local REALTIME_PORT=$((BASE + 18))
  local AGENTS_PORT=$((BASE + 19))

  {
    echo ""
    echo "# ===== Local workspace overrides (setup.local.sh) ====="
    write_env_var "ORGANON_WORKSPACE_NAME" "${ORGANON_WORKSPACE_NAME:-$(basename "$PWD")}"
    write_env_var "ORGANON_HOME_DIR" "$PWD/$DEV_DATA_DIR"
    write_env_var "ORGANON_PORT_BASE" "$BASE"
    echo ""
    echo "# Per-workspace ports"
    write_env_var "LOCAL_PG_PORT" "$LOCAL_PG_PORT"
    write_env_var "LOCAL_NEON_PROXY_PORT" "$LOCAL_NEON_PROXY_PORT"
    write_env_var "LOCAL_REDIS_PORT" "$LOCAL_REDIS_PORT"
    write_env_var "LOCAL_SRH_PORT" "$LOCAL_SRH_PORT"
    write_env_var "DATABASE_URL" "$DATABASE_URL"
    write_env_var "DATABASE_URL_UNPOOLED" "$DATABASE_URL_UNPOOLED"
    echo ""
    echo "# Relay host directory: real redis behind the SRH HTTP shim"
    write_env_var "KV_REST_API_URL" "http://localhost:$LOCAL_SRH_PORT"
    write_env_var "KV_REST_API_TOKEN" "$LOCAL_KV_TOKEN_VALUE"
    write_env_var "KV_URL" "redis://localhost:$LOCAL_REDIS_PORT"
    echo ""
    echo "# Workspace ports"
    write_env_var "WEB_PORT" "$WEB_PORT"
    write_env_var "API_PORT" "$API_PORT"
    write_env_var "MARKETING_PORT" "$MARKETING_PORT"
    write_env_var "ADMIN_PORT" "$ADMIN_PORT"
    write_env_var "DOCS_PORT" "$DOCS_PORT"
    write_env_var "DESKTOP_VITE_PORT" "$DESKTOP_VITE_PORT"
    write_env_var "DESKTOP_NOTIFICATIONS_PORT" "$DESKTOP_NOTIFICATIONS_PORT"
    write_env_var "STREAMS_PORT" "$STREAMS_PORT"
    write_env_var "STREAMS_INTERNAL_PORT" "$STREAMS_INTERNAL_PORT"
    write_env_var "CODE_INSPECTOR_PORT" "$CODE_INSPECTOR_PORT"
    write_env_var "RELAY_PORT" "$RELAY_PORT"
    write_env_var "USERCONTENT_DEV_PORT" "$USERCONTENT_DEV_PORT"
    write_env_var "SANDBOX_GATE_DEV_PORT" "$SANDBOX_GATE_DEV_PORT"
    write_env_var "REALTIME_PORT" "$REALTIME_PORT"
    write_env_var "AGENTS_PORT" "$AGENTS_PORT"
    echo ""
    echo "# Cross-app URLs (allocated ports)"
    write_env_var "NEXT_PUBLIC_API_URL" "http://localhost:$API_PORT"
    write_env_var "NEXT_PUBLIC_WEB_URL" "http://localhost:$WEB_PORT"
    write_env_var "NEXT_PUBLIC_MARKETING_URL" "http://localhost:$MARKETING_PORT"
    write_env_var "NEXT_PUBLIC_ADMIN_URL" "http://localhost:$ADMIN_PORT"
    write_env_var "NEXT_PUBLIC_DOCS_URL" "http://localhost:$DOCS_PORT"
    write_env_var "NEXT_PUBLIC_DESKTOP_URL" "http://localhost:$DESKTOP_VITE_PORT"
    write_env_var "RELAY_URL" "http://localhost:$RELAY_PORT"
    write_env_var "NEXT_PUBLIC_RELAY_URL" "http://localhost:$RELAY_PORT"
    # Organon has no realtime service: the local API serves the desktop's nudges.
    write_env_var "REALTIME_URL" "http://localhost:$API_PORT"
    write_env_var "NEXT_PUBLIC_REALTIME_URL" "http://localhost:$REALTIME_PORT"
    write_env_var "EXPO_PUBLIC_REALTIME_URL" "http://localhost:$REALTIME_PORT"
    write_env_var "REALTIME_NUDGE_SECRET" "fake-realtime-nudge-secret"
    write_env_var "ORGANON_WEB_URL" "http://localhost:$WEB_PORT"
    write_env_var "USERCONTENT_URL" "http://frame.usercontent.localhost:$USERCONTENT_DEV_PORT"
    write_env_var "MEDIA_URL" "http://media.usercontent.localhost:$USERCONTENT_DEV_PORT"
    write_env_var "AGENTS_URL" "http://localhost:$AGENTS_PORT"
    # A subdomain per workspace and port, as in production: with one shared
    # origin the desktop's per-URL tickets for a workspace's two ports would
    # overwrite each other. Chromium resolves *.localhost to loopback itself.
    write_env_var "SANDBOX_GATE_ORIGIN" "http://*.localhost:$SANDBOX_GATE_DEV_PORT"
    echo ""
    echo "# Streams URLs"
    write_env_var "PORT" "$STREAMS_PORT"
    write_env_var "STREAMS_URL" "http://localhost:$STREAMS_PORT"
    write_env_var "NEXT_PUBLIC_STREAMS_URL" "http://localhost:$STREAMS_PORT"
    write_env_var "STREAMS_INTERNAL_URL" "http://127.0.0.1:$STREAMS_INTERNAL_PORT"
    echo ""
    echo "# Mobile (Expo)"
    write_env_var "EXPO_PUBLIC_API_URL" "http://localhost:$API_PORT"
    write_env_var "EXPO_PUBLIC_POSTHOG_KEY" "phc_local_dev_disabled"
  } >> .env

  assert_unique_ports "$WEB_PORT" "$API_PORT" "$MARKETING_PORT" "$ADMIN_PORT" \
    "$DOCS_PORT" "$DESKTOP_VITE_PORT" "$DESKTOP_NOTIFICATIONS_PORT" "$STREAMS_PORT" \
    "$STREAMS_INTERNAL_PORT" "$CODE_INSPECTOR_PORT" "$RELAY_PORT" "$USERCONTENT_DEV_PORT" \
    "$SANDBOX_GATE_DEV_PORT" "$REALTIME_PORT" "$AGENTS_PORT" "$LOCAL_PG_PORT" "$LOCAL_NEON_PROXY_PORT" \
    "$LOCAL_REDIS_PORT" "$LOCAL_SRH_PORT" || return 1

  cat > "$ORGANON_SCRIPT_DIR/ports.json" <<PORTSJSON
{
  "ports": [
    { "port": $WEB_PORT, "label": "Web" },
    { "port": $API_PORT, "label": "API" },
    { "port": $MARKETING_PORT, "label": "Marketing" },
    { "port": $ADMIN_PORT, "label": "Admin" },
    { "port": $DOCS_PORT, "label": "Docs" },
    { "port": $DESKTOP_VITE_PORT, "label": "Desktop Vite" },
    { "port": $DESKTOP_NOTIFICATIONS_PORT, "label": "Notifications" },
    { "port": $STREAMS_PORT, "label": "Streams" },
    { "port": $USERCONTENT_DEV_PORT, "label": "Usercontent Worker" },
    { "port": $SANDBOX_GATE_DEV_PORT, "label": "Gate Worker" },
    { "port": $AGENTS_PORT, "label": "Agents Web" },
    { "port": $LOCAL_PG_PORT, "label": "Postgres" },
    { "port": $LOCAL_NEON_PROXY_PORT, "label": "Neon Proxy" },
    { "port": $LOCAL_REDIS_PORT, "label": "Redis" },
    { "port": $LOCAL_SRH_PORT, "label": "Redis HTTP (SRH)" }
  ]
}
PORTSJSON

  success "Workspace .env, ports.json written"
  return 0
}

local_write_config_overlay() {
  echo "🔧 Writing .organon/config.local.json (untracked overlay)..."
  cat > "$ORGANON_SCRIPT_DIR/config.local.json" <<'CONFIGLOCAL'
{
  "setup": ["./.organon/setup.local.sh"]
}
CONFIGLOCAL
  success "config.local.json written — worktrees will use setup.local.sh"
  return 0
}

local_setup_main() {
  FAILED_STEPS=()
  SKIPPED_STEPS=()

  echo "🚀 Setting up Organon for LOCAL development..."
  echo "   The app serves its own API in the desktop process; no database or Docker stack."
  echo ""

  local_ensure_env || step_failed "Prepare .env"
  local_check_dependencies || step_failed "Check dependencies"
  step_install_dependencies || step_failed "Install dependencies"
  local_allocate_ports || step_failed "Allocate ports"
  local_write_env || step_failed "Write workspace .env"
  step_seed_env_placeholders || step_failed "Seed .env placeholders"
  local_write_config_overlay || step_failed "Write config overlay"

  print_summary "Local setup"
}

local_setup_main "$@"
