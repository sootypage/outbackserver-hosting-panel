#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
[[ -f .env ]] || { echo 'Run installer.sh to configure this installation.' >&2; exit 1; }
docker compose version >/dev/null
read_setting() { sed -n "s/^$1=//p" .env | tail -n 1; }

start_panel() {
  [[ -f panel.compose.yml ]] || { echo 'The panel is not installed.' >&2; return 1; }
  local target=$1
  local -a args=(--env-file .env -p outback-panel -f panel.compose.yml)
  local -a services=()
  [[ ! -f panel-source.compose.yml ]] || args+=(-f panel-source.compose.yml)
  [[ ! -f panel-release.compose.yml ]] || args+=(-f panel-release.compose.yml)
  if [[ -f discord.compose.yml ]]; then
    args+=(-f discord.compose.yml)
    [[ ! -f discord-release.compose.yml ]] || args+=(-f discord-release.compose.yml)
    if [[ "$target" != panel && -f panel-release.compose.yml && ! -f discord-release.compose.yml &&
          -z "${OUTBACK_DISCORD_IMAGE:-}" && -z "$(read_setting OUTBACK_DISCORD_IMAGE)" ]]; then
      local installed_image
      installed_image=$(docker compose "${args[@]}" config web | awk '
        /^  [^ ]/ { web = ($0 == "  web:") }
        web && /^    image: / { print $2 }
      ')
      [[ -n "$installed_image" ]] || { echo 'Could not resolve the installed panel image for Discord.' >&2; return 1; }
      export OUTBACK_DISCORD_IMAGE="$installed_image"
    fi
  elif [[ "$target" == discord ]]; then
    echo 'The Discord bot is not installed. Select the Discord bot option in installer.sh.' >&2
    return 1
  fi
  case "$target" in
    panel) services+=(web) ;;
    discord) services+=(discord) ;;
    all)
      services+=(web)
      [[ ! -f discord.compose.yml ]] || services+=(discord)
      ;;
  esac
  local domain
  domain=$(read_setting OUTBACK_DOMAIN)
  if [[ -n "$domain" ]]; then
    export OUTBACK_PANEL_URL="https://$domain" OUTBACK_PANEL_BIND=127.0.0.1
    if [[ "$(read_setting OUTBACK_EXTERNAL_PROXY)" != true ]]; then
      args+=(--profile domain)
      services+=(proxy)
    fi
  fi
  local -a build=()
  if [[ -f panel-source.compose.yml && ! -f panel-release.compose.yml ]]; then
    if [[ -f discord.compose.yml && "$target" != panel ]]; then
      # Both services use the panel image. Build it before Compose resolves the worker image.
      docker compose "${args[@]}" build web
      build+=(--no-build)
    else
      build+=(--build)
    fi
  fi
  docker compose "${args[@]}" up -d "${build[@]}" "${services[@]}"
}
start_node() {
  [[ -f node.compose.yml ]] || { echo 'The node is not installed.' >&2; return 1; }
  local -a args=(--env-file .env -p outback-node -f node.compose.yml)
  [[ ! -f node-release.compose.yml ]] || args+=(-f node-release.compose.yml)
  docker compose "${args[@]}" up -d
  echo 'On first start, get the pairing code with: docker compose --env-file .env -p outback-node -f node.compose.yml logs node'
}

if [[ "$#" == 2 && "$1" == discord && "$2" == bot ]]; then
  set -- discord
fi
if (($# > 1)); then
  echo 'Usage: ./start.sh [panel|node|discord bot|all]' >&2
  exit 2
fi
case "${1:-all}" in
  panel) start_panel panel ;;
  discord) start_panel discord ;;
  node) start_node ;;
  all)
    if [[ -f panel.compose.yml ]]; then start_panel all; fi
    if [[ -f node.compose.yml ]]; then start_node; fi
    ;;
  *) echo 'Usage: ./start.sh [panel|node|discord bot|all]' >&2; exit 2 ;;
esac
