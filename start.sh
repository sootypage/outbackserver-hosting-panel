#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
[[ -f .env ]] || { echo 'Run installer.sh to configure this installation.' >&2; exit 1; }
docker compose version >/dev/null
read_setting() { sed -n "s/^$1=//p" .env | tail -n 1; }

start_panel() {
  [[ -f panel.compose.yml ]] || { echo 'The panel is not installed.' >&2; return 1; }
  local -a args=(--env-file .env -p outback-panel -f panel.compose.yml)
  [[ ! -f panel-source.compose.yml ]] || args+=(-f panel-source.compose.yml)
  [[ ! -f panel-release.compose.yml ]] || args+=(-f panel-release.compose.yml)
  local domain
  domain=$(read_setting OUTBACK_DOMAIN)
  if [[ -n "$domain" ]]; then
    export OUTBACK_PANEL_URL="https://$domain" OUTBACK_PANEL_BIND=127.0.0.1
    args+=(--profile domain)
  fi
  if [[ -f panel-source.compose.yml && ! -f panel-release.compose.yml ]]; then
    docker compose "${args[@]}" up -d --build
  else
    docker compose "${args[@]}" up -d
  fi
}
start_node() {
  [[ -f node.compose.yml ]] || { echo 'The node is not installed.' >&2; return 1; }
  local -a args=(--env-file .env -p outback-node -f node.compose.yml)
  [[ ! -f node-release.compose.yml ]] || args+=(-f node-release.compose.yml)
  docker compose "${args[@]}" up -d
  echo 'On first start, get the pairing code with: docker compose --env-file .env -p outback-node -f node.compose.yml logs node'
}

case "${1:-all}" in
  panel) start_panel ;;
  node) start_node ;;
  all)
    if [[ -f panel.compose.yml ]]; then start_panel; fi
    if [[ -f node.compose.yml ]]; then start_node; fi
    ;;
  *) echo 'Usage: ./start.sh [panel|node|all]' >&2; exit 2 ;;
esac
