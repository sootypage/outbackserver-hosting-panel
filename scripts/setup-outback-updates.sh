#!/usr/bin/env bash
set -euo pipefail
umask 077
cd -- "$(dirname -- "$0")"

[[ -f .env && ( -f panel.compose.yml || -f node.compose.yml ) ]] || {
  echo 'Run this from an existing OutbackServer Hosting installation.' >&2
  exit 1
}
for binary in curl jq flock docker openssl systemctl tar; do
  command -v "$binary" >/dev/null || { echo "Install $binary to enable one-click updates." >&2; exit 1; }
done
[[ -d /run/systemd/system ]] || { echo 'Start systemd on this Linux host to enable automatic update checks.' >&2; exit 1; }
docker info --format '{{.ServerVersion}}' >/dev/null
[[ -f outback-update-host.sh && -f outback-update-runner.sh ]]
directory=$(pwd -P)
if [[ "$directory" =~ [[:cntrl:]] ]]; then
  echo 'The installation directory cannot contain control characters.' >&2
  exit 1
fi

admin=()
if ((EUID != 0)); then admin=(sudo); fi
"${admin[@]}" systemctl show --property=Version >/dev/null

unit_id=$(printf '%s' "$directory" | sha256sum | cut -c 1-16)
unit="outback-update-$unit_id"
scratch=$(mktemp -d .update-setup.XXXXXX)
trap 'rm -f -- "$scratch/.env" "$scratch/$unit.service" "$scratch/$unit.timer"; rmdir -- "$scratch"' EXIT
if [[ -f panel.compose.yml ]]; then
  grep -q 'OUTBACK_UPDATER_TOKENS:' panel.compose.yml || {
    echo 'The installed panel Compose file must pass OUTBACK_UPDATER_TOKENS to the web service.' >&2
    exit 1
  }
  old_tokens=$(sed -n 's/^OUTBACK_UPDATER_TOKENS=//p' .env | tail -n 1)
  tokens=$old_tokens
  add_token() {
    local name=$1
    if [[ ",$tokens," =~ ,$name=[a-zA-Z0-9_-]{32,128}, ]]; then return; fi
    tokens="${tokens:+$tokens,}$name=$(openssl rand -hex 32)"
  }
  add_token panel
  if [[ -f discord.compose.yml ]]; then add_token discord; fi
  if [[ "$tokens" != "$old_tokens" ]]; then
    sed '/^OUTBACK_UPDATER_TOKENS=/d' .env > "$scratch/.env"
    printf '\nOUTBACK_UPDATER_TOKENS=%s\n' "$tokens" >> "$scratch/.env"
    mv -- "$scratch/.env" .env
    echo 'Restart the panel once with ./start.sh panel to load its update credentials.'
  fi
fi

unit_directory=${directory//\\/\\\\}
unit_directory=${unit_directory//\"/\\\"}
unit_directory=${unit_directory//%/%%}
cat > "$scratch/$unit.service" <<EOF
[Unit]
Description=Apply OutbackServer Hosting updates ($unit_id)
After=docker.service network-online.target
Wants=network-online.target

[Service]
Type=oneshot
User=$(id -u)
UMask=0077
ExecStart=:/bin/bash "$unit_directory/outback-update-host.sh"
TimeoutStartSec=35min
EOF
cat > "$scratch/$unit.timer" <<EOF
[Unit]
Description=Check for queued OutbackServer Hosting updates ($unit_id)

[Timer]
OnBootSec=30s
OnUnitInactiveSec=30s
AccuracySec=5s

[Install]
WantedBy=timers.target
EOF
if command -v systemd-analyze >/dev/null; then
  systemd-analyze verify "$scratch/$unit.service" "$scratch/$unit.timer"
fi
"${admin[@]}" install -m 0644 "$scratch/$unit.service" "/etc/systemd/system/$unit.service"
"${admin[@]}" install -m 0644 "$scratch/$unit.timer" "/etc/systemd/system/$unit.timer"
"${admin[@]}" systemctl daemon-reload
if ! "${admin[@]}" systemctl enable --now "$unit.timer"; then
  "${admin[@]}" systemctl --no-pager --full status "$unit.timer" "$unit.service" || true
  "${admin[@]}" journalctl --no-pager -n 20 -u "$unit.timer" -u "$unit.service" || true
  exit 1
fi
echo "Automatic update checks enabled. To view logs, run journalctl -u $unit.service."
