# OutbackServer Hosting

OutbackServer Hosting is a self-hosted panel for selling and managing game servers, Discord bots, and websites. Customers choose a plan and region in the shop. The panel provisions their server in Docker on a compatible hosting node.

[Download the installer](https://github.com/sootypage/outbackserver-hosting-panel/releases) · [Installation](#installation) · [Configure the shop](#configure-the-shop) · [Publish from Windows](#publish-from-windows)

## Installation

Use a Linux host with Bash, Docker Engine, the Docker Compose plugin, `curl`, `openssl`, and `tar`.

1. Download `installer.sh` from a GitHub release and run it on your Linux host.

   ```bash
   bash installer.sh
   ```

2. Select the components you want. The Discord bot can be installed with the panel, with the panel and node, or added to an existing panel installation with option **6**. The installer saves the configuration in the installation directory’s `.env`. For the panel, choose whether to build from source or use the published image. Choose **Yes** when prompted to enable one-click updates.
3. Change into the installation directory and start the installed services. The default directory is `~/outbackserver-hosting`.

   ```bash
   cd ~/outbackserver-hosting
   ./start.sh
   ```

   Run `./start.sh panel`, `./start.sh node`, or `./start.sh discord bot` to select a component. The bot command also starts the panel services it depends on.

4. Open the panel at the host and port you entered during setup. The default is port `8000`. Complete the setup wizard to create the administrator account.

If you use a domain, point its DNS record at the panel host and allow ports 80 and 443. The included Caddy service handles HTTPS. To add a domain later, set `OUTBACK_DOMAIN` in the installation’s `.env` and run `./start.sh panel`. Keep the same `APP_ENCRYPTION_KEY` when upgrading an existing installation.

If a reverse proxy or Cloudflare Tunnel already handles HTTPS for your domain, set `OUTBACK_EXTERNAL_PROXY=true` in the installation’s `.env`. Keep `OUTBACK_DOMAIN` set to the public hostname and point the external proxy at the panel’s local HTTP port, such as `http://127.0.0.1:40001` for `OUTBACK_PANEL_PORT=40001`.

Docker restarts the panel, node, and Discord worker after a process exits unexpectedly or the Docker daemon starts again. Leave the containers running and make sure Docker starts at boot. On a Linux host with systemd, enable the system Docker service with `sudo systemctl enable docker.service containerd.service`. [Docker Engine startup guide](https://docs.docker.com/engine/install/linux-postinstall/#configure-docker-to-start-on-boot-with-systemd)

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
| **Databases** | Create a database on an eligible host, link a database from another server you own, or save a connection URL for an external database. Use the connection details in your game plugin or application. |
| **Server Split** | Choose a spare IP and port already assigned to an eligible stopped Minecraft server. The panel moves that allocation and the selected RAM, disk, and CPU to a new server on the same node. The original files stay on the source server. |

Use **Admin → DNS → Add domain** to connect each Cloudflare zone you manage. Give the token **Zone Read** and **DNS Edit** for the zone, then set its customer subdomain suffix and price. The panel uses the matching zone to publish A or AAAA records for node hostnames. A standard HTTPS address for a hosted website requires a reverse proxy and TLS for that website’s domain.

Register a running database engine in **Admin → Database Hosts**, then assign it in your **Databases** node’s **Database Hosts** tab. New databases require a server with database slots and an available host. Customers can supply database credentials during creation or let the panel generate them. Linked databases share the original credentials and stay managed from the source server.

Set **Extra ports** on a paid shop upgrade to sell additional allocation slots. Customers select the upgrade at checkout and then assign ports from the node’s available allocations using **Allocations**. Keep enough free ports in each node’s allocation pool.

### Self-hosted DNS

Set the following in the panel’s installation `.env` and restart it to use your own DNS record service. The DNS host must already be authoritative for the domains you list.

```dotenv
OUTBACK_DNS_API_URL=https://dns-api.example.com/dns_records
OUTBACK_DNS_API_TOKEN=replace-with-your-api-token
OUTBACK_DNS_SUFFIXES=outbackservers-minecraftservers.xyz,outbackservers.xyz
```

The URL points to a record-management HTTP API. The panel uses bearer authentication and expects `{"success":true,"result":...}` responses. Keep the endpoint reachable from the panel container.

| Method | Request and result |
| --- | --- |
| `GET` | List the exact hostname passed as `name.exact`. Return a result array of records with `id`, `type`, `content`, `comment`, and optional `proxied`. |
| `POST` | Create a record from `type`, `name`, `content`, `comment`, `ttl`, and `proxied`. |
| `PATCH /{id}` | Update the identified record using the same body as `POST`. |
| `DELETE /{id}` | Delete the identified record and return `result: null` on success. |

The API must preserve `comment` so the panel can identify its own records. The same panel can keep its Cloudflare connection for other domains. A free server can claim one hosted subdomain during checkout or later under **Subdomains**. The panel publishes a CNAME to the node’s public hostname after provisioning. Players connect using that name and their assigned port.

## Accounts and public status

Visitors can view the homepage at `/` and the public status page at `/status`. Customers can sign in with their email address or username. To offer Discord or GitHub sign-in, select the provider in **Admin → Social sign-in**, enter its OAuth credentials, and register the callback URL shown in the panel.

Use **Admin → Settings → Application → Enable Registration** to allow or block new signups. Existing accounts can still sign in when registration is off.

Nodes are hidden from the public status page by default. Turn on **Show on public status page** for each node you want listed. **Maintenance mode** marks a published node as under maintenance and pauses new deployments to it. The page refreshes every 30 seconds and displays 30 days of recorded status checks.

The status page also lists the hosting panel and Discord bot. Panel history records internal health checks while the monitor is active. Use an external monitor to measure public panel reachability during an outage. The Discord status reflects slash-command registration and the panel’s connection to Discord’s API.

### Support and Discord

Visitors can read the knowledge base at `/support`. Signed-in users can open tickets and reply there. Staff with **Settings → Update** permission can work through **Admin → Support tickets**.

1. Create an app and bot in the [Discord Developer Portal](https://discord.com/developers/applications). Install it with the `bot` and `applications.commands` scopes in each Discord server where you want it. Give it **View Channel** and **Send Messages** in notification channels.
2. Select a Discord bot option in the installer. Set `OUTBACK_DISCORD_BOT_TOKEN`, `OUTBACK_DISCORD_PUBLIC_KEY`, and `OUTBACK_DISCORD_APPLICATION_ID` if you skipped them during installation, then run `./start.sh discord bot`. When adding the worker to an existing panel, update the panel code or image to a release that supports this worker first.
3. In the Discord Developer Portal, set **Interactions Endpoint URL** to `https://panel.example.com/api/discord/interactions` using your public HTTPS panel address. The public panel verifies Discord’s signatures and the worker registers `/outback` globally for all servers where the app is installed. [Discord’s interaction documentation](https://docs.discord.com/developers/interactions/receiving-and-responding)
4. In **Admin → Discord**, select a Discord server and pick its channels for paid server provisioning, server deletions, and new support tickets. Repeat for every server where you want notifications. Leave an event blank to disable it in that server. Notifications contain event references. Ticket text and console output stay out of those posts.

Users run `/outback link` and enter the one-time code and a scoped API key in **Support → Discord** on the panel. A key can use the user permission `servers.read` to list servers and any of `control.start`, `control.stop`, `control.restart`, `control.read-console`, and `control.console` for the corresponding server actions. `/outback console` returns a private snapshot of recent output. `/outback command` sends one game command. Users can disconnect the bot or revoke the key from their panel account.

### SSH and SFTP keys

Run `ssh-keygen -t ed25519` on your device. Add the `.pub` file under **Account → SSH Keys**. Use the same private key for every server you can access. Select it as a client identity file. Servers on a node share the node’s SSH/SFTP host and port. The `username.serverID` from the server’s connection details routes the session to the right server for each user.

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

The release tag identifies the source used for the release. Publish a new tag to ship later workspace changes. Panel release images embed the version from their tag so the update banner and the running panel report the same version.

### Deploy updates from the panel

Set `OUTBACK_RELEASE_REPOSITORY` to the public GitHub repository in `owner/repository` format. **Admin → Updates** checks for releases tagged `panel-vX.Y.Z`, `wings-vX.Y.Z`, or `db-agent-vX.Y.Z`. The Discord bot appears as its own target when installed as a worker and uses the panel’s released image. Each component release needs a pinned GHCR image reference in its description. The Windows release workflow publishes panel and node releases with those references.

If GitHub shows the tag but the panel shows **No newer release**, check that the build completed and that the published release notes include the matching image digest on its own line, without Markdown formatting. For example, panel release notes need a line in the format `ghcr.io/sootypage/outbackserver-hosting-panel-panel@sha256:<64-character digest>`. Use the digest from the build for that tag, then click **Check for updates**.

On an existing installation, run the installer from a release that includes one-click updates and choose **7) Enable one-click updates on an existing installation**. Select the directory that contains your existing `.env`. Run the setup once on each Linux Docker host and restart the panel with `./start.sh panel` if the installer adds credentials. The setup uses systemd for background checks and needs Bash, curl, jq, flock, and Docker Compose. If the installer reports a missing tool, install it and run `./setup-outback-updates.sh` from the installation directory.

In **Admin → Updates**, select **Check for updates** and then **Install update** on the panel, Discord worker, or paired node card. The host checks for queued work approximately every 30 seconds. A separate node host needs to reach its panel over HTTPS. Nodes use the credentials saved when they paired. The Discord worker has its own update target when installed as a separate service.

The Updates page shows the deployment stage, elapsed time, and an estimate of the time remaining. The runner restarts the selected service and checks that it comes back. During a panel restart, the page reconnects and reloads after the update succeeds. If you set up the runner before progress reporting was added, run installer option **7** from the newer release once to refresh the host scripts.

For a custom deployment, you can still schedule [the update runner](scripts/outback-update-runner.sh) directly.

- Set `OUTBACK_PANEL_URL` and the `OUTBACK_UPDATE_TARGET` shown in Admin. Give each target a separate `OUTBACK_UPDATER_TOKEN` of at least 32 characters. In the panel’s `OUTBACK_UPDATER_TOKENS`, enter matching `target=token` pairs separated by commas.
- Set `OUTBACK_COMPOSE_SERVICE` and list the files in `OUTBACK_COMPOSE_FILES` in order, separated by `:`. Set `OUTBACK_COMPOSE_PROJECT` to the existing project name when you start the service with `-p`.
- Set a separate `OUTBACK_UPDATE_OVERRIDE` file per target and include it in future manual Compose commands. For installer-managed services, use `panel-release.compose.yml`, `node-release.compose.yml`, or `discord-release.compose.yml` in the installation directory so `start.sh` picks it up. For the bot runner, use target `discord`, project `outback-panel`, service `discord`, and the panel and Discord Compose files for your installation.

If the new service fails its startup check, the runner restores the prior image configuration.

## Development and license

See [DEVELOPMENT.md](DEVELOPMENT.md) for the local development setup. The [frontend](frontend/) uses React and Mantine, the [backend](backend/) uses Rust and Axum, and PostgreSQL migrations live in [database/migrations](database/migrations/).

Read the [contributing guide](CONTRIBUTING.md) before opening a pull request. Use the [security policy](SECURITY.md) to report vulnerabilities privately.

OutbackServer Hosting is based on the upstream Calagopus panel and distributed under the [MIT License](LICENSE).
