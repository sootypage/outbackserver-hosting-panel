#!/usr/bin/env bash
set -euo pipefail

runner_url=${OUTBACK_RUNNER_URL:-${OUTBACK_PANEL_URL:-}}
: "${runner_url:?Set the deployed panel URL}"
: "${OUTBACK_UPDATER_TOKEN:?Set the token for this target}"
: "${OUTBACK_UPDATE_TARGET:?Set panel, discord, node:UUID, or db-agent:UUID}"
: "${OUTBACK_COMPOSE_SERVICE:?Set the local Compose service name}"
: "${OUTBACK_COMPOSE_FILES:?Set the Compose paths in order, separated by colons}"

[[ "$runner_url" =~ ^https://[^/@?#]+(/[^?#]*)?$ || "$runner_url" =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?/?$ ]]
[[ "$OUTBACK_UPDATE_TARGET" =~ ^(panel|discord|(node|db-agent):[0-9a-fA-F-]{36})$ ]]
[[ "$OUTBACK_COMPOSE_SERVICE" =~ ^[a-zA-Z0-9_-]+$ ]]
if [[ ! "$OUTBACK_UPDATER_TOKEN" =~ ^[a-zA-Z0-9_-]{32,128}$ ]]; then
  [[ "$OUTBACK_UPDATE_TARGET" == node:* &&
     "$OUTBACK_UPDATER_TOKEN" =~ ^[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+$ &&
     "${#OUTBACK_UPDATER_TOKEN}" == 81 ]]
fi

override=$(realpath -m -- "${OUTBACK_UPDATE_OVERRIDE:-./compose.outback-release.yml}")
mkdir -p -- "$(dirname -- "$override")"
exec 9>"$override.lock"
flock -n 9 || exit 0

IFS=: read -r -a files <<< "$OUTBACK_COMPOSE_FILES"
compose=(docker compose)
if [[ -f .env ]]; then compose+=(--env-file .env); fi
if [[ -n "${OUTBACK_COMPOSE_PROJECT:-}" ]]; then compose+=(-p "$OUTBACK_COMPOSE_PROJECT"); fi
for path in "${files[@]}"; do compose+=(-f "$path"); done
endpoint="${runner_url%/}/api/release-runner/$OUTBACK_UPDATE_TARGET"
call() {
  printf 'Authorization: Bearer %s\n' "$OUTBACK_UPDATER_TOKEN" |
    curl --silent --show-error --fail --max-time 20 --header @- "$@"
}

job=$(call --request POST "$endpoint")
id=$(jq -r '.job.uuid // empty' <<< "$job")
[[ -n "$id" ]] || exit 0
[[ "$id" =~ ^[0-9a-fA-F-]{36}$ ]]
image=$(jq -er '.job.image' <<< "$job")
[[ "$image" =~ ^ghcr\.io/[a-z0-9._-]+/[a-z0-9._-]+@sha256:[0-9a-f]{64}$ ]]

buffer=$(mktemp "${override}.tmp.XXXXXX")
backup=$(mktemp "${override}.old.XXXXXX")
had_override=false
if [[ -f "$override" ]]; then
  cp -- "$override" "$backup"
  had_override=true
fi
trap 'rm -f -- "$buffer" "$backup"' EXIT
printf 'services:\n  %s:\n    image: %s\n' "$OUTBACK_COMPOSE_SERVICE" "$image" > "$buffer"

applied=false
if timeout 480 docker pull "$image"; then
  mv -- "$buffer" "$override"
  if "${compose[@]}" -f "$override" up -d --no-build --no-deps --wait --wait-timeout 120 "$OUTBACK_COMPOSE_SERVICE" &&
     { [[ "$OUTBACK_UPDATE_TARGET" != panel ]] ||
       curl --silent --show-error --fail --max-time 5 --retry 12 --retry-delay 5 --retry-all-errors \
         --retry-max-time 85 "${runner_url%/}/api/public/status" >/dev/null; }; then
    applied=true
  else
    if $had_override; then
      mv -- "$backup" "$override"
      "${compose[@]}" -f "$override" up -d --no-build --no-deps "$OUTBACK_COMPOSE_SERVICE" || true
    else
      rm -f -- "$override"
      "${compose[@]}" up -d --no-build --no-deps "$OUTBACK_COMPOSE_SERVICE" || true
    fi
  fi
fi
call --retry 8 --retry-delay 5 --retry-all-errors --request POST --header 'Content-Type: application/json' \
  --data "{\"applied\":$applied}" "$endpoint/$id" >/dev/null
