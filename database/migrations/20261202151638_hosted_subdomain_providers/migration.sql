ALTER TABLE "server_domains" ADD COLUMN "shop_order_uuid" uuid;
ALTER TABLE "server_domains" ADD COLUMN "provider" text DEFAULT 'cloudflare' NOT NULL;
ALTER TABLE "server_domains" ADD CONSTRAINT "server_domains_shop_order_uuid_shop_orders_uuid_fkey" FOREIGN KEY ("shop_order_uuid") REFERENCES "shop_orders"("uuid") ON DELETE CASCADE;