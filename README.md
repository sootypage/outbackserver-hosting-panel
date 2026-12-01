# OutbackServer Hosting

OutbackServer Hosting is a self-hosted panel for selling and managing game servers, Discord bots, and websites. Customers choose a plan and region in the shop. The panel provisions their server in Docker on a compatible hosting node.

[Download the installer](https://github.com/sootypage/outbackserver-hosting-panel/releases) · [Installation](#installation) · [Configure the shop](#configure-the-shop) · [Publish from Windows](#publish-from-windows)

## Installation

Use a Linux host with Bash, Docker Engine, the Docker Compose plugin, `curl`, `openssl`, and `tar`.

1. Download `installer.sh` from a GitHub release and run it on your Linux host.

   ```bash
   bash installer.sh
   ```

2. Select **Panel and node**, **Panel only**, or **Node only**. The installer saves the configuration in the installation directory’s `.env`. For the panel, choose whether to build from source or use the published image.
3. Change into the installation directory and start the installed services. The default directory is `~/outbackserver-hosting`.

   ```bash
   cd ~/outbackserver-hosting-panel
   ./start.sh
   ```

   Run `./start.sh panel` or `./start.sh node` to start a single component.

4. Open the panel at the host and port you entered during setup. The default is port `8000`. Complete the setup wizard to create the administrator account.

If you use a domain, point its DNS record at the panel host and allow ports 80 and 443. The included Caddy service handles HTTPS. To add a domain later, set `OUTBACK_DOMAIN` in the installation’s `.env` and run `./start.sh panel`. Keep the same `APP_ENCRYPTION_KEY` when upgrading an existing installation.

## Add a hosting node

1. On the node host, get the pairing code from the node logs.

   ```bash
   docker compose --env-file .env -p outback-node -f node.compose.yml logs node
   ```

2. In **Admin → Nodes → Create**, enter the node’s reachable IP address or URL and its pairing code. Select or create its region. If both services run on the same host, the panel container can use `host.docker.internal` to reach the node’s published port.
3. Choose the node’s role. **Game servers only** handles games, **Websites and Discord bots only** handles those workloads, **Databases only** handles databases, and **Everything** supports all workload types.
4. For a hosting node, add port allocations and set its public hostname. Customers connect using the hostname and assigned port, such as `denver-01.example.com:25565`. For a database node, register its database service in **Admin → Database Hosts** and link it from the node’s **Database Hosts** tab.

The admin node view shows CPU, memory, and storage information when the node reports it. The shop checks node availability, workload type, and capacity when assigning orders. Offline nodes and nodes in maintenance mode are skipped.

## Configure the shop

1. In **Admin → Nests → Eggs**, import a compatible egg or use the guided editor to create one. For Minecraft, configure a runtime for each server type you offer, such as Paper, Fabric, Forge, or NeoForge, with the supported versions and the egg’s version variable.
2. In **Admin → Shop → Add product**, choose the server type, runtimes, and eligible regions. Set each plan’s RAM, disk, CPU, snapshot slots, and optional database slots. Paid products can also have resource upgrades.
3. Publish the product. Customers can choose a plan, enter a server name, select a runtime and version where applicable, and choose an available region.

Enable **List under Free Servers** to offer every plan for a product at zero cost. Create separate products to offer the same game as both a free and a paid option. Each account can have one free server at a time across all products. Free claims skip payment and have no billing expiry. Deleting the server through **Billing** releases the slot after removal.

### Payments and billing

- **Pricing.** Set plan prices per 30 days in AUD. Customers can prepay for 30 days, 3 months, 6 months, or 1 year. Renewals are manual.
- **Payment methods.** Customers can pay with AUD account credits or Stripe Checkout. For cards, set `SHOP_STRIPE_SECRET_KEY` in the panel’s `.env`, configure the public panel URL, and restart the panel. Use a Stripe test key to verify checkout before taking live payments. In **Admin → Billing**, configure exchange rates for additional card currencies such as USD and EUR.
- **Cancellation.** Canceling a server or upgrade takes effect at the next monthly billing boundary, up to the paid-through date. A server remains accessible until that cutoff. At cutoff, the panel stops and locks the server and credits eligible unused prepaid time after the cancellation day (UTC) to the customer’s AUD balance.
- **Grace period.** After cancellation takes effect or a term expires, users have 30 days to renew or download a server file archive. Server management is restricted during that period. Afterward, the panel deletes the server and its split servers. Export separately hosted databases before access ends.
- **Admin controls.** **Admin → Billing** can extend access to a paid server or reopen it during the grace period. **Delete now** removes the server and requires typing `DELETE`.

## Manage servers

| Tab | What it does |
| --- | --- |
| **Snapshots** | Create and restore point-in-time copies using the panel’s configured backup storage. |
| **Subusers** | Invite collaborators and choose their permissions. |
| **Subdomains** | Request or buy a hosted name with account credits, or link a domain you control. The panel shows the DNS records needed to verify ownership and point the domain at the node. |
| **Server Split** | Allocate CPU, RAM, and disk from an eligible stopped Minecraft server to a new server on the same node. The original files stay on the source server. |

Connect a Cloudflare zone in **Admin → DNS** to let the panel manage DNS records. Use a token with **Zone Read** and **DNS Edit** for that zone, then set the customer subdomain suffix and price. The panel can also publish A or AAAA records for node hostnames. A standard HTTPS address for a hosted website requires a reverse proxy and TLS for that website’s domain.

## Accounts and public status

Visitors can view the homepage at `/` and the public status page at `/status`. Customers can sign in with their email address or username. To offer Discord or GitHub sign-in, select the provider in **Admin → Social sign-in**, enter its OAuth credentials, and register the callback URL shown in the panel.

Use **Admin → Settings → Application → Enable Registration** to allow or block new signups. Existing accounts can still sign in when registration is off.

Nodes are hidden from the public status page by default. Turn on **Show on public status page** for each node you want listed. **Maintenance mode** marks a published node as under maintenance and pauses new deployments to it. The page refreshes every 30 seconds and displays 30 days of recorded status checks.

## Publish from Windows

From this repository’s folder in PowerShell, preview what will be published.

```powershell
.\start.bat -Preview
```

To publish the source to GitHub, run `.\start.bat`, type `YES` when prompted, and leave the version blank. To publish the source and build an installer release, supply a version.

```powershell
.\start.bat -Version 1.4.1
```

Use `-Component panel` or `-Component node` to release just one component. If the requested release tags already exist, enter an unused version or press Enter to publish source only. An empty-repository warning is expected on the first upload. The publisher skips local `.env` files, dependency caches, and hosting data. After GitHub Actions succeeds, the release contains `installer.sh`.

### Deploy updates from the panel

Set `OUTBACK_RELEASE_REPOSITORY` to the public GitHub repository in `owner/repository` format. **Admin → Updates** checks for releases tagged `panel-vX.Y.Z`, `wings-vX.Y.Z`, or `db-agent-vX.Y.Z`. Each component release needs a pinned GHCR image reference in its description. The Windows release workflow publishes panel and node releases with those references.

To apply updates from admin, schedule [the update runner](scripts/outback-update-runner.sh) on each Linux Docker host. The runner uses Bash, curl, jq, flock, and Docker Compose.

- Set `OUTBACK_PANEL_URL` and the `OUTBACK_UPDATE_TARGET` shown in Admin. Give each target a separate `OUTBACK_UPDATER_TOKEN` of at least 32 characters. In the panel’s `OUTBACK_UPDATER_TOKENS`, enter matching `target=token` pairs separated by commas.
- Set `OUTBACK_COMPOSE_SERVICE` and list the files in `OUTBACK_COMPOSE_FILES` in order, separated by `:`. Set `OUTBACK_COMPOSE_PROJECT` to the existing project name when you start the service with `-p`.
- Set a separate `OUTBACK_UPDATE_OVERRIDE` file per target and include it in future manual Compose commands. For installer-managed services, use `panel-release.compose.yml` or `node-release.compose.yml` in the installation directory so `start.sh` picks it up.

If the new service fails its startup check, the runner restores the prior image configuration.

## Development and license

See [DEVELOPMENT.md](DEVELOPMENT.md) for the local development setup. The [frontend](frontend/) uses React and Mantine, the [backend](backend/) uses Rust and Axum, and PostgreSQL migrations live in [database/migrations](database/migrations/).

OutbackServer Hosting is built on the upstream Calagopus panel. The original copyright notice and MIT license are in [LICENSE](LICENSE).
