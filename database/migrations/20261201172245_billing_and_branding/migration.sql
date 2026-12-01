CREATE TABLE "billing_currencies" (
	"code" varchar(3) PRIMARY KEY,
	"rate" integer NOT NULL
);

CREATE TABLE "billing_domain_purchases" (
	"uuid" uuid PRIMARY KEY,
	"user_uuid" uuid NOT NULL,
	"name" text NOT NULL,
	"amount" integer NOT NULL,
	"currency" varchar(3) NOT NULL,
	"created" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE "billing_services" (
	"uuid" uuid PRIMARY KEY,
	"server_uuid" uuid,
	"user_uuid" uuid NOT NULL,
	"root_uuid" uuid NOT NULL,
	"starts_at" timestamp with time zone DEFAULT now() NOT NULL,
	"paid_until" timestamp with time zone NOT NULL,
	"cancel_at" timestamp with time zone,
	"locked_at" timestamp with time zone,
	"delete_after" timestamp with time zone,
	"deleted_at" timestamp with time zone,
	"deleting" boolean DEFAULT false NOT NULL,
	"suspended_servers" jsonb DEFAULT '[]' NOT NULL,
	"sync_pending" jsonb DEFAULT '[]' NOT NULL,
	"upgrades" jsonb DEFAULT '[]' NOT NULL,
	"next_attempt" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE INDEX "billing_services_user_idx" ON "billing_services" ("user_uuid");
CREATE UNIQUE INDEX "billing_services_server_idx" ON "billing_services" ("server_uuid");
ALTER TABLE "billing_services" ADD CONSTRAINT "billing_services_uuid_shop_orders_uuid_fkey" FOREIGN KEY ("uuid") REFERENCES "shop_orders"("uuid");
ALTER TABLE "billing_services" ADD CONSTRAINT "billing_services_server_uuid_servers_uuid_fkey" FOREIGN KEY ("server_uuid") REFERENCES "servers"("uuid") ON DELETE SET NULL;

UPDATE settings SET value = 'OutbackServer Hosting' WHERE key = 'app::name' AND value = 'Calagopus';
INSERT INTO billing_domain_purchases (uuid,user_uuid,name,amount,currency,created)
SELECT uuid,user_uuid,name,price,'usd',created FROM server_domains
WHERE kind='managed' AND status='active' AND price>0 AND NOT reservation;
