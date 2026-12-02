#!/usr/bin/env bash
set -euo pipefail
umask 077
repo=sootypage/outbackserver-hosting-panel
ref=${OUTBACK_INSTALL_REF:-main}
[[ "$ref" =~ ^(main|[0-9a-f]{40}|panel-v[0-9]+\.[0-9]+\.[0-9]+|wings-v[0-9]+\.[0-9]+\.[0-9]+)$ ]] || { echo 'Invalid installer release ref.' >&2; exit 1; }
base="https://raw.githubusercontent.com/$repo/$ref"
for command in curl openssl tar docker; do command -v "$command" >/dev/null || { echo "Install $command first." >&2; exit 1; }; done
docker compose version >/dev/null || { echo 'Install the Docker Compose plugin.' >&2; exit 1; }

ask() {
  local answer
  read -r -p "$1 [$2]: " answer
  printf '%s' "${answer:-$2}"
}
port_ok() { [[ "$1" =~ ^[1-9][0-9]{0,4}$ ]] && (( $1 <= 65535 )); }
printf 'OutbackServer Hosting installer\n1) Panel and node\n2) Panel only\n3) Node only\n4) Panel, node and Discord bot\n5) Panel and Discord bot\n6) Add the Discord bot to an existing panel installation\n7) Enable one-click updates on an existing installation\n'
choice=$(ask 'Installation type' 1)
bot=false
case "$choice" in
  1) panel=true; node=true ;;
  2) panel=true; node=false ;;
  3) panel=false; node=true ;;
  4) panel=true; node=true; bot=true ;;
  5) panel=true; node=false; bot=true ;;
  6) panel=false; node=false; bot=true ;;
  7) panel=false; node=false ;;
  *) echo 'Choose a number from 1 to 7.' >&2; exit 2 ;;
esac
directory=$(ask 'Installation directory' "$HOME/outbackserver-hosting")
mkdir -p -- "$directory"
cd -- "$directory"
if [[ "$choice" == 7 ]]; then
  [[ -f .env && ( -f panel.compose.yml || -f node.compose.yml ) ]] || {
    echo 'Choose the directory of an existing OutbackServer installation.' >&2; exit 1;
  }
elif [[ "$choice" == 6 ]]; then
  [[ -f .env && -f panel.compose.yml ]] || { echo 'Choose the directory of an existing OutbackServer panel installation.' >&2; exit 1; }
elif [[ -e .env ]]; then
  echo 'An installation already exists here. Use option 6 to add Discord or option 7 to enable one-click updates.' >&2
  exit 1
fi
fetch() { curl --fail --silent --show-error --location --proto '=https' --output "$2" "$base/$1"; }
pending=$(mktemp -d .install.XXXXXX)
env_tmp="$pending/.env"
trap 'rm -f -- "$pending/.env" "$pending/start.sh" "$pending/discord.compose.yml" "$pending/setup-outback-updates.sh" "$pending/outback-update-host.sh" "$pending/outback-update-runner.sh"; rmdir -- "$pending"' EXIT

install_updater() {
  local script
  for script in setup-outback-updates.sh outback-update-host.sh outback-update-runner.sh; do
    fetch "scripts/$script" "$pending/$script"
  done
  for script in setup-outback-updates.sh outback-update-host.sh outback-update-runner.sh; do
    install -m 0700 "$pending/$script" "$script"
  done
}

if [[ "$choice" == 7 ]]; then
  install_updater
  ./setup-outback-updates.sh
  exit
fi

fetch start.sh "$pending/start.sh"
chmod +x "$pending/start.sh"
if [[ "$choice" == 6 ]]; then
  cat .env > "$env_tmp"
  printf '\n' >> "$env_tmp"
fi

if $panel; then
  read -r -p 'Panel domain (press Enter to skip): ' domain
  domain=${domain,,}
  if [[ -n "$domain" && ! "$domain" =~ ^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]+$ ]]; then
    echo 'Enter a hostname without https:// or a path.' >&2; exit 1
  fi
  panel_port=$(ask 'Panel port' 8000)
  port_ok "$panel_port" || { echo 'Invalid panel port.' >&2; exit 1; }
  if [[ -n "$domain" ]]; then
    panel_url="https://$domain"
    bind=127.0.0.1
    echo 'Point the domain to this host and allow ports 80 and 443 for HTTPS.'
  else
    panel_host=$(ask 'Panel hostname or IPv4 address' localhost)
    [[ "$panel_host" =~ ^[a-zA-Z0-9][a-zA-Z0-9.-]*$ ]] || { echo 'Invalid panel host.' >&2; exit 1; }
    panel_url="http://$panel_host:$panel_port"
    bind=0.0.0.0
  fi
  fetch deploy/panel.compose.yml panel.compose.yml
  image_method=$(ask 'Build the panel from source? (yes/no)' yes)
  case "$image_method" in
    yes|y)
      archive=$(mktemp panel-source.XXXXXX)
      curl --fail --silent --show-error --location --proto '=https' "https://api.github.com/repos/$repo/tarball/$ref" --output "$archive"
      mkdir -p -- source
      tar -xzf "$archive" -C source --strip-components=1 --no-same-owner --no-same-permissions
      rm -f -- "$archive"
      fetch deploy/panel-source.compose.yml panel-source.compose.yml
      panel_image=outbackserver-panel:local
      ;;
    no|n) panel_image="ghcr.io/$repo-panel:latest" ;;
    *) echo 'Answer yes or no.' >&2; exit 2 ;;
  esac
  {
    printf 'OUTBACK_PANEL_URL=%s\nOUTBACK_PANEL_PORT=%s\nOUTBACK_PANEL_BIND=%s\nOUTBACK_DOMAIN=%s\n' "$panel_url" "$panel_port" "$bind" "$domain"
    printf 'OUTBACK_PANEL_IMAGE=%s\nOUTBACK_RELEASE_REPOSITORY=%s\n' "$panel_image" "$repo"
    printf 'APP_ENCRYPTION_KEY=%s\nPOSTGRES_PASSWORD=%s\n' "$(openssl rand -hex 32)" "$(openssl rand -hex 24)"
    printf 'SHOP_STRIPE_SECRET_KEY=\nOUTBACK_UPDATER_TOKENS=\n'
  } >> "$env_tmp"
fi

if $node; then
  node_name=$(ask 'Node name (letters, digits, and hyphens)' outback-node)
  [[ "$node_name" =~ ^[a-zA-Z0-9][a-zA-Z0-9-]{0,62}$ ]] || { echo 'Invalid node name.' >&2; exit 1; }
  api_port=$(ask 'Node API port' 8080)
  sftp_port=$(ask 'Node SFTP port' 2022)
  port_ok "$api_port" && port_ok "$sftp_port" && [[ "$api_port" != "$sftp_port" ]] ||
    { echo 'Enter two different valid node ports.' >&2; exit 1; }
  if $panel && [[ "$panel_port" == "$api_port" || "$panel_port" == "$sftp_port" ]]; then
    echo 'Choose distinct panel and node ports.' >&2; exit 1
  fi
  timezone=$(ask 'Node timezone' UTC)
  [[ "$timezone" =~ ^[a-zA-Z0-9/_+-]+$ ]] || { echo 'Invalid timezone.' >&2; exit 1; }
  fetch deploy/node.compose.yml node.compose.yml
  mkdir -p -- node-config node-logs
  {
    printf 'OUTBACK_NODE_NAME=%s\nOUTBACK_NODE_API_PORT=%s\nOUTBACK_NODE_SFTP_PORT=%s\nOUTBACK_NODE_TIMEZONE=%s\n' "$node_name" "$api_port" "$sftp_port" "$timezone"
    printf 'OUTBACK_NODE_IMAGE=docker.io/calagopus/wings:latest\nOUTBACK_NODE_UID=988\nOUTBACK_NODE_GID=988\nOUTBACK_NODE_USER=outback\n'
  } >> "$env_tmp"
fi

if $bot; then
  fetch deploy/discord.compose.yml "$pending/discord.compose.yml"
  has_bot_setting() { grep -q "^$1=..*" "$env_tmp" 2>/dev/null; }
  if ! has_bot_setting OUTBACK_DISCORD_APPLICATION_ID; then
    read -r -p 'Discord application ID (Enter to configure later): ' discord_application
    [[ -z "$discord_application" || "$discord_application" =~ ^[0-9]{1,20}$ ]] || { echo 'Invalid Discord application ID.' >&2; exit 1; }
    printf 'OUTBACK_DISCORD_APPLICATION_ID=%s\n' "$discord_application" >> "$env_tmp"
  fi
  if ! has_bot_setting OUTBACK_DISCORD_PUBLIC_KEY; then
    read -r -p 'Discord application public key (Enter to configure later): ' discord_public_key
    [[ -z "$discord_public_key" || "$discord_public_key" =~ ^[a-fA-F0-9]{64}$ ]] || { echo 'Invalid Discord public key.' >&2; exit 1; }
    printf 'OUTBACK_DISCORD_PUBLIC_KEY=%s\n' "$discord_public_key" >> "$env_tmp"
  fi
  if ! has_bot_setting OUTBACK_DISCORD_BOT_TOKEN; then
    read -r -s -p 'Discord bot token (Enter to configure later): ' discord_bot_token
    printf '\n' >&2
    [[ -z "$discord_bot_token" || "$discord_bot_token" =~ ^[a-zA-Z0-9._-]+$ ]] || { echo 'Invalid Discord bot token.' >&2; exit 1; }
    printf 'OUTBACK_DISCORD_BOT_TOKEN=%s\n' "$discord_bot_token" >> "$env_tmp"
  fi
  mv -- "$pending/discord.compose.yml" discord.compose.yml
fi

mv -- "$pending/start.sh" start.sh
mv -- "$env_tmp" .env
printf '\nInstalled in %s\nRun ./start.sh to start all installed services. Settings are in .env.\n' "$PWD"
if [[ "$(ask 'Enable one-click updates from Admin → Updates? (yes/no)' yes)" =~ ^(yes|y)$ ]]; then
  install_updater
  if ! ./setup-outback-updates.sh; then
    echo 'To finish setting up automatic updates after installing the required tools, run ./setup-outback-updates.sh.'
  fi
fi
if $bot; then
  printf 'Use ./start.sh discord bot to start the bot and its panel dependencies.\n'
  if [[ "$choice" == 6 ]]; then
    printf 'Update your existing panel to a release that supports the Discord worker before starting it.\n'
  fi
fi
if command -v systemctl >/dev/null && [[ -d /run/systemd/system ]] &&
   [[ $(systemctl is-enabled docker.service 2>/dev/null || true) == disabled ]]; then
  printf 'Enable Docker at boot with sudo systemctl enable docker.service containerd.service\n'
fi
