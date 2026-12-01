# OutbackServer Hosting

Docker hosting for game servers, Discord bots, and websites, with a shop, billing, and regional deployment.

Based on the upstream [Calagopus panel](https://github.com/calagopus/panel). See [LICENSE](LICENSE) for the upstream copyright notice.

## Features

- **Rust backend** - a fast, efficient backend built on Tokio and Axum.
- **Modern frontend** - React, Mantine, and Tailwind for a clean, responsive UI.
- **Extensible by design** - first-class extension systems for backend and frontend, no hacky patches or overrides, real plugin APIs.
- **Egg compatible** - reuses Pterodactyl-style eggs, including a Rust port of Laravel's validation rules.
- **Migration friendly** - import your existing setup from [Pterodactyl](https://calagopus.com/docs/additional/migrations/pterodactyl) or [Pelican](https://calagopus.com/docs/additional/migrations/pelican).

## Installation

Download `installer.sh` from [Releases](https://github.com/sootypage/outbackserver-hosting-panel/releases) and run `bash installer.sh` on a Linux host with Docker, Docker Compose, curl, OpenSSL, and tar. Choose panel and node, panel only, or node only. The installer writes settings into the installation's `.env`. Use `./start.sh` to start everything installed, or `./start.sh panel` and `./start.sh node` individually. A panel installation can build from source or use an OutbackServer image. The node uses a compatible Wings container and its own Compose service.

To use a domain, point it at the host and open ports 80 and 443 for HTTPS. You can add a domain later by setting `OUTBACK_DOMAIN` in `.env` and restarting the panel. To pair a node on the same machine as the panel, use the Docker host gateway or a reachable host address.

### Publish from Windows

Run `start.bat -Preview` to inspect the staged source. Run `start.bat` to publish to `sootypage/outbackserver-hosting-panel` using your Git credentials. The publisher omits local environment files, dependency caches and hosting data. Leave the version blank to publish source only. Enter a version such as `1.4.0` to trigger GitHub Actions to publish images and attach a downloadable installer. Add `-Version 1.4.0 -Component panel` or `-Component node` to publish only one component. GitHub Actions and write access to GitHub Packages are required.

### Social sign-in

Customers can register with a username, email and password, then sign in using their email or username. In **Admin → Social sign-in**, choose the Discord or GitHub preset and enter that provider’s OAuth client ID and secret. Save, then register the displayed callback URL at the provider. Turn on account registration in Application settings to allow new social signups. GitHub uses the verified primary email, and Discord requires a verified email address.

### Public homepage and node status

The public homepage is at `/`, the server dashboard is at `/dashboard`, and guests and signed-in users can open `/status`. Use **Admin → Settings → Application → Enable Registration** to hide signup and block new password or social registrations. Existing users can still log in.

Use **Admin → Nodes → Settings → Maintenance mode** to pause deployments to a node and mark it on the public status page. The primary panel probes nodes every 30 seconds. The status page also refreshes every 30 seconds and shows the last 30 UTC days of recorded checks. Scheduled maintenance and missed samples are shown separately from downtime. New deployments require an available node and a successful live check.

Nodes start hidden from the public status page. Enable **Show on public status page** when adding a node or in an existing node’s settings. The visibility setting controls public listing independently of deployment eligibility.

### Hosting shop

Build this checkout of the panel as an all-in-one Docker stack:

```sh
docker compose -f compose.aio.yml -f compose.shop.yml up --build -d
```

Set `APP_ENCRYPTION_KEY` in your environment or Compose `.env` file before starting. When upgrading an existing installation, keep its encryption key and use the same Compose project name. To offer card payments, set `SHOP_STRIPE_SECRET_KEY` and set the panel’s public URL in its application settings. Use a Stripe test key for test purchases. The primary panel worker verifies Checkout Sessions directly with Stripe and provisions confirmed orders in the background.

1. Set up a Wings node in each region you plan to offer. Give the node free port allocations and enough RAM and disk for your plans.
2. Import an egg or go to **Admin → Nests → Eggs → Create** to use the guided editor. For each Minecraft server type and version you sell, use an egg that installs that software and reads the version from the variable you select.
3. Go to **Admin → Shop → Add product**. Choose a server type, add plans and optional resource upgrades, select the regions and runtimes, and publish the product. Paid plans and upgrades are priced per 30 days in AUD. Users with the `shop.manage` admin permission can also issue or remove account credits.
4. Open **Shop** from the dashboard to order a server and follow its installation. Discord bot and website templates can start from files uploaded by the customer. Websites use their assigned node address and port.

Enable **List under Free Servers** on a product to publish all of its plans in the Free Servers category. Each account can claim one free server at a time across the whole shop. Claims use the same regional provisioning as paid orders and skip payment. Free servers have no billing expiry. Use **Billing → Delete now** to release the slot once the server is removed.

The **Snapshots** tab creates and restores point-in-time copies using the panel’s configured backup storage. **Subusers** gives collaborators their own access and permissions. A Minecraft owner can use **Server Split** while the source server is stopped. The split transfers RAM, disk, and CPU limits to a fresh server on the same node. The original files and world stay on the source server.

### Pair a hosting node

1. Open **Admin → Nodes → Create**. Enter your Wings IP or URL and its pairing code, then select or create the region.
2. Choose **Game servers only**, **Websites and Discord bots only**, **Databases only**, or **Everything**. Shop orders use compatible nodes in the customer’s selected region. Use the **Hosting workload** field when creating servers directly from the admin panel.
3. For a compute node, add its public DNS hostname and the IP and ports Wings can bind. Point the hostname’s A or AAAA record at the node’s public IP, and make those ports reachable. The panel displays addresses such as `denver-01.example.com:25565`.
4. For a database-only node, register its database service in **Admin → Database Hosts**, then link it from the node’s **Database Hosts** tab. Eligible servers in that region can use the linked host. Set **Database slots** on a shop plan to let customers create databases.

### Manage DNS and server subdomains

Open **Admin → DNS**. Connect one Cloudflare zone using its zone ID and an API token scoped to **Zone Read** and **DNS Edit** for that zone. Set a customer suffix such as `play.example.com` and a one-time price in cents. A price of zero makes requests free. Use **Publish a node address** to create a DNS-only A or AAAA record for the public hostname configured on a node. Enter the node’s public address and keep the hosting ports reachable.

Owners can open **Manage Server → Subdomains** to request or buy a name in the hosting zone with account credits. The panel reserves credits until the DNS record is created and returns them if the name conflicts or the owner cancels before activation. Owners can also link a domain they already control. The panel shows a CNAME target and a TXT ownership challenge, then checks public DNS. Root domains can use a flattened alias or matching A or AAAA records. Players and visitors use the hostname with the server’s assigned port. Standard HTTPS website addresses require a reverse proxy and TLS for the chosen domain.

### OutbackServer Hosting billing

Customers can prepay for 30 days, 3 months, 6 months, or 1 year. The initial purchase and renewals use account credits or Stripe Checkout through `SHOP_STRIPE_SECRET_KEY`. Renewals are manual. Shop prices and account credits use AUD. In **Admin → Billing**, set the price conversion for USD, EUR, NZD, GBP, CAD, or another supported currency before offering it at card checkout. Older receipts keep their original currency.

Canceling a server or upgrade schedules it for the next monthly anniversary, capped at the paid-through date. A new 30-day plan remains available for its full 30 days. The panel shows the effective date before confirmation. A canceled server stays online through its scheduled cutoff. At cutoff, the panel stops and suspends the workload and credits the unused prepaid time after the cancellation day (UTC) through the paid term to the customer’s AUD balance. A canceled or expired server then has a 30-day grace period with management restricted. The owner can renew or download a read-only archive of files stored on the server. Separately hosted databases should be exported before access ends. After grace, the worker deletes the server, including split servers attached to the same plan. **Admin → Billing** can extend access and reopen a billing-locked server. **Delete now** requires typing `DELETE`. Hosting orders from before billing was enabled stay in purchase history and are exempt from automatic expiry.

### GitHub updates

Set `OUTBACK_RELEASE_REPOSITORY=owner/repository` for a public GitHub repository and restart the panel. **Admin → Updates** checks the repository and displays an in-panel notification when a newer release is found. Publish releases with tags such as `panel-v1.4.0`, `wings-v1.4.0`, or `db-agent-v1.4.0`. Include a standalone image reference in the release description using `ghcr.io/owner/repository-panel@sha256:<64-character-image-digest>`. Use the matching `-wings` or `-db-agent` package suffix for agents.

Run `bash scripts/outback-update-runner.sh` regularly on each Linux Docker host that should accept updates from the panel. Set the runner environment on that host with `OUTBACK_PANEL_URL`, `OUTBACK_UPDATE_TARGET` (`panel`, `node:UUID`, or `db-agent:UUID` as shown in Admin), `OUTBACK_UPDATER_TOKEN`, `OUTBACK_COMPOSE_SERVICE`, and `OUTBACK_COMPOSE_FILES` (ordered paths separated with `:`). Set a separate token of at least 32 characters for each target in the panel's `OUTBACK_UPDATER_TOKENS`, using comma-separated `target=token` pairs. Use a different `OUTBACK_UPDATE_OVERRIDE` file for each target, and include that override in future manual Compose operations on its service. Install Bash, curl, jq, flock, and the Docker Compose plugin on the runner host. The install button queues a pinned image for that host. The runner reports completion and restores the previous Compose image if the new service fails its startup check.

## Roadmap

Tracked publicly here:

- [Frontend](https://notes.rjns.dev/workspace/cb7ccae8-0508-4f90-9161-d1e69b0ca8f0/oXJcC5ei3IQhEf1RFCh6K)
- [Backend](https://notes.rjns.dev/workspace/cb7ccae8-0508-4f90-9161-d1e69b0ca8f0/xfvzMIFHkFSMnOfO_WUEO)

## Project Structure

<details>
<summary>Repository layout</summary>

- [**`frontend/`**](./frontend/) - The frontend of the panel, built with React, Mantine, and Tailwind.
  - [**`extensions/*`**](./frontend/extensions/) - Frontend extensions, such as themes and plugins.
- [**`backend/`**](./backend/) - The backend of the panel, built with Rust and Axum.
- [**`backend-extensions/*`**](./backend-extensions/) - Backend extensions, such as auth providers and database drivers.
- [**`database/`**](./database/) - Database migrations using Drizzle.
- [**`database-migrator/`**](./database-migrator/) - A tool to run database migrations, built with Rust and SQLx.
- [**`shared/`**](./shared/) - Shared code between backend parts, mainly relevant for extensions.
- [**`wings-api/`**](./wings-api/) - An auto-generated API client for the Wings API, built with Rust.
  - [**`generator-src/`**](./wings-api/generator-src/) - The source for the API generator, written in TypeScript.
- [**`rule-validator/`**](./rule-validator/) - A semi-port of Laravel's validation rules in Rust for use with eggs.
- [**`schema-extension/`**](./schema-extension/)
  - [**`core/`**](./schema-extension/core/) - Core library for the schema extension system.
  - [**`derive/`**](./schema-extension/derive/) - A proc macro to derive schema extensions.

</details>

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](./CONTRIBUTING.md) for PR guidelines, open an issue to discuss larger changes first, and check the [Discord](https://discord.gg/uSM8tvTxBV) if you want to chat through an idea before writing code.

## Acknowledgments

Calagopus builds on the ideas and ecosystem of [Pterodactyl](https://github.com/pterodactyl/panel) and [Pelican](https://github.com/pelican-dev/panel). Thanks to those projects and their communities.

## License

See [LICENSE](https://github.com/calagopus/panel/blob/main/LICENSE).

## Star History

![Star History Chart](https://api.star-history.com/chart?repos=calagopus/panel&type=date&legend=top-left&sealed_token=B2O-QGHUHAa_2R6TXAtmVmA-ASHkIyhBD3Rm6jlD9mOeO9XJsHW0uBvsZ-5zINucUHJPH5c29w8c7lL_2Kr7tb5770-KK58lG2pGrET0ksegRMrP1IEbft05EdOtyO6RAUCo1FCK5gnNscF6lwXhRp5LLQd08n2sZgUisdnct1irxGRvQmzUx9o-Bk4o)
