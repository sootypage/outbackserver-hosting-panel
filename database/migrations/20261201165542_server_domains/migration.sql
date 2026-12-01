CREATE TABLE "dns_settings" (
	"id" integer PRIMARY KEY,
	"zone_id" varchar(32) NOT NULL,
	"zone_name" varchar(253) NOT NULL,
	"suffix" varchar(253) NOT NULL,
	"token" bytea NOT NULL,
	"price" integer NOT NULL,
	"enabled" boolean DEFAULT true NOT NULL,
	CONSTRAINT "dns_settings_singleton" CHECK ("id" = 1)
);

CREATE TABLE "server_domains" (
	"uuid" uuid PRIMARY KEY,
	"server_uuid" uuid,
	"user_uuid" uuid NOT NULL,
	"name" varchar(253) NOT NULL,
	"kind" text NOT NULL,
	"status" text NOT NULL,
	"price" integer DEFAULT 0 NOT NULL,
	"reservation" boolean DEFAULT false NOT NULL,
	"target" varchar(253),
	"created" timestamp with time zone DEFAULT now() NOT NULL,
	"next_attempt" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE INDEX "server_domains_server_idx" ON "server_domains" ("server_uuid");
CREATE INDEX "server_domains_queue_idx" ON "server_domains" ("kind","next_attempt");
CREATE UNIQUE INDEX "server_domains_managed_name_idx" ON "server_domains" ("name") WHERE "kind" = 'managed' AND "status" <> 'unavailable';
CREATE UNIQUE INDEX "server_domains_custom_name_idx" ON "server_domains" ("server_uuid","name") WHERE "kind" = 'custom';
ALTER TABLE "server_domains" ADD CONSTRAINT "server_domains_server_uuid_servers_uuid_fkey" FOREIGN KEY ("server_uuid") REFERENCES "servers"("uuid") ON DELETE SET NULL;
