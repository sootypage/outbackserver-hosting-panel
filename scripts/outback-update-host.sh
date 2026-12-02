#!/usr/bin/env bash
set -euo pipefail
umask 077
cd -- "$(dirname -- "$0")"

read_setting() {
  sed -n "s/^$1=//p" .env | tail -n 1
}

run_target() {
  local target=$1 url=$2 token=$3 project=$4 service=$5 files=$6 override=$7
  OUTBACK_UPDATE_TARGET="$target" OUTBACK_RUNNER_URL="$url" OUTBACK_UPDATER_TOKEN="$token" \
    OUTBACK_COMPOSE_PROJECT="$project" OUTBACK_COMPOSE_SERVICE="$service" \
    OUTBACK_COMPOSE_FILES="$files" OUTBACK_UPDATE_OVERRIDE="$override" \
    bash ./outback-update-runner.sh
}

run_panel_targets() {
  local port url entry target token files panel_files discord_files failed=0
  local -a tokens
  port=$(read_setting OUTBACK_PANEL_PORT)
  url="http://127.0.0.1:${port:-8000}"
  files=panel.compose.yml
  if [[ -f panel-source.compose.yml ]]; then files+=:panel-source.compose.yml; fi
  panel_files=$files
  if [[ -f discord.compose.yml ]]; then
    panel_files+=:discord.compose.yml
    if [[ -f discord-release.compose.yml ]]; then panel_files+=:discord-release.compose.yml; fi
  fi
  discord_files=$files
  if [[ -f panel-release.compose.yml ]]; then discord_files+=:panel-release.compose.yml; fi
  discord_files+=:discord.compose.yml

  if [[ -n "$(read_setting OUTBACK_DOMAIN)" ]]; then
    export OUTBACK_PANEL_URL="https://$(read_setting OUTBACK_DOMAIN)" OUTBACK_PANEL_BIND=127.0.0.1
  fi
  IFS=, read -ra tokens <<< "$(read_setting OUTBACK_UPDATER_TOKENS)"
  for entry in "${tokens[@]}"; do
    entry=${entry#"${entry%%[![:space:]]*}"}
    target=${entry%%=*}
    token=${entry#*=}
    [[ "$token" =~ ^[a-zA-Z0-9_-]{32,128}$ ]] || continue
    case "$target" in
      panel)
        run_target panel "$url" "$token" outback-panel web "$panel_files" panel-release.compose.yml || failed=1
        ;;
      discord)
        if [[ -f discord.compose.yml ]]; then
          run_target discord "$url" "$token" outback-panel discord "$discord_files" discord-release.compose.yml || failed=1
        fi
        ;;
    esac
  done
  return "$failed"
}

read_node_setting() {
  # Wings writes these as top-level scalar values in its generated configuration.
  sed -nE "s/^$1:[[:blank:]]*['\"]?([^[:blank:]'\"]+)['\"]?([[:blank:]].*)?$/\1/p" <<< "$2" | head -n 1
}

run_node_target() {
  local config container data uuid url id token
  for config in config.yml config.yaml; do
    if [[ -r "node-config/$config" ]]; then
      data=$(cat "node-config/$config")
      break
    fi
  done
  if [[ -z "${data:-}" ]]; then
    # Wings can restrict the configuration file to its container user.
    container=$(docker compose --env-file .env -p outback-node -f node.compose.yml ps -a -q node) || return 1
    [[ -n "$container" ]] || return 0
    for config in config.yml config.yaml; do
      if data=$(docker cp "$container:/etc/calagopus-wings/$config" - 2>/dev/null | tar -xOf - 2>/dev/null); then break; fi
    done
  fi
  uuid=$(read_node_setting uuid "${data:-}")
  url=$(read_node_setting remote "${data:-}")
  id=$(read_node_setting token_id "${data:-}")
  token=$(read_node_setting token "${data:-}")
  if [[ ! "$uuid" =~ ^[0-9a-fA-F-]{36}$ || ! "$id" =~ ^[A-Za-z0-9]{16}$ || ! "$token" =~ ^[A-Za-z0-9]{64}$ ]]; then
    return 0
  fi
  run_target "node:${uuid,,}" "$url" "$id.$token" outback-node node node.compose.yml node-release.compose.yml
}

result=0
if [[ -f panel.compose.yml ]]; then run_panel_targets || result=1; fi
if [[ -f node.compose.yml ]]; then run_node_target || result=1; fi
exit "$result"
