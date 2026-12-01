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
printf 'OutbackServer Hosting installer\n1) Panel and node\n2) Panel only\n3) Node only\n'
choice=$(ask 'Installation type' 1)
case "$choice" in
  1) panel=true; node=true ;;
  2) panel=true; node=false ;;
  3) panel=false; node=true ;;
  *) echo 'Choose 1, 2, or 3.' >&2; exit 2 ;;
esac
directory=$(ask 'Installation directory' "$HOME/outbackserver-hosting")
mkdir -p -- "$directory"
cd -- "$directory"
if [[ -e .env ]]; then echo 'An installation already exists here. Edit its .env or choose a different directory.' >&2; exit 1; fi
fetch() { curl --fail --silent --show-error --location --proto '=https' --output "$2" "$base/$1"; }
fetch start.sh start.sh
chmod +x start.sh
env_tmp=$(mktemp .env.install.XXXXXX)
trap 'rm -f -- "$env_tmp"' EXIT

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

mv -- "$env_tmp" .env
printf '\nInstalled in %s\nRun ./start.sh, ./start.sh panel, or ./start.sh node. Settings are in .env.\n' "$PWD"
