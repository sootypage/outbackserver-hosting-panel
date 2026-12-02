CREATE TABLE "server_database_links" (
	"uuid" uuid PRIMARY KEY,
	"server_uuid" uuid NOT NULL,
	"owner_uuid" uuid NOT NULL,
	"database_uuid" uuid,
	"external_url" bytea,
	"label" varchar(100) NOT NULL,
	CONSTRAINT "server_database_links_source_check" CHECK (("database_uuid" IS NULL) <> ("external_url" IS NULL))
);

ALTER TABLE "dns_settings" DROP CONSTRAINT "dns_settings_singleton";
ALTER TABLE "server_domains" ADD COLUMN "dns_zone_id" varchar(32);
ALTER TABLE "dns_settings" DROP COLUMN "id";
ALTER TABLE "dns_settings" ADD PRIMARY KEY ("zone_id");
CREATE UNIQUE INDEX "dns_settings_suffix_idx" ON "dns_settings" ("suffix");
CREATE UNIQUE INDEX "server_database_links_managed_idx" ON "server_database_links" ("server_uuid","database_uuid");
ALTER TABLE "server_database_links" ADD CONSTRAINT "server_database_links_server_uuid_servers_uuid_fkey" FOREIGN KEY ("server_uuid") REFERENCES "servers"("uuid") ON DELETE CASCADE;
ALTER TABLE "server_database_links" ADD CONSTRAINT "server_database_links_database_uuid_server_databases_uuid_fkey" FOREIGN KEY ("database_uuid") REFERENCES "server_databases"("uuid") ON DELETE CASCADE;
ALTER TABLE "server_domains" ADD CONSTRAINT "server_domains_dns_zone_id_dns_settings_zone_id_fkey" FOREIGN KEY ("dns_zone_id") REFERENCES "dns_settings"("zone_id");

UPDATE "server_domains"
SET "dns_zone_id" = (SELECT "zone_id" FROM "dns_settings" LIMIT 1)
WHERE "kind" = 'managed' AND "provider" = 'cloudflare' AND "dns_zone_id" IS NULL;
