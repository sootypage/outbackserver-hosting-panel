ALTER TABLE "nodes" ADD COLUMN "hosting_kind" text DEFAULT 'everything' NOT NULL;
ALTER TABLE "nodes" ADD COLUMN "server_hostname" varchar(253);
CREATE UNIQUE INDEX "nodes_server_hostname_idx" ON "nodes" (lower("server_hostname"));
ALTER TABLE "nodes" ADD CONSTRAINT "nodes_hosting_kind_check" CHECK ("hosting_kind" IN ('everything', 'game_servers', 'website_bots', 'databases'));
UPDATE servers
SET labels = (servers.labels::jsonb || jsonb_build_object('calagopus.shop.category', shop_orders.configuration->>'category'))::json
FROM shop_orders
WHERE shop_orders.server_uuid = servers.uuid
  AND shop_orders.configuration->>'category' IN ('game', 'minecraft', 'website', 'discord_bot')
  AND NOT (servers.labels::jsonb ? 'calagopus.shop.category');
