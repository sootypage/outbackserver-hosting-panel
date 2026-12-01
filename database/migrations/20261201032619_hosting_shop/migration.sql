CREATE TABLE "shop_credit_entries" (
	"uuid" uuid PRIMARY KEY,
	"user_uuid" uuid NOT NULL,
	"amount" integer NOT NULL
);

CREATE TABLE "shop_orders" (
	"uuid" uuid PRIMARY KEY,
	"user_uuid" uuid NOT NULL,
	"configuration" jsonb NOT NULL,
	"amount" integer NOT NULL,
	"status" text NOT NULL,
	"stripe_session" text,
	"checkout_url" text,
	"server_uuid" uuid,
	"created" timestamp with time zone DEFAULT now() NOT NULL,
	"next_attempt" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE "shop_products" (
	"uuid" uuid PRIMARY KEY,
	"configuration" jsonb NOT NULL
);

CREATE INDEX "shop_credit_entries_user_idx" ON "shop_credit_entries" ("user_uuid");
CREATE INDEX "shop_orders_user_idx" ON "shop_orders" ("user_uuid","created");
CREATE INDEX "shop_orders_queue_idx" ON "shop_orders" ("status","next_attempt");