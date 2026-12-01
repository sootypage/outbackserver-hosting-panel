CREATE TABLE "billing_paid_terms" (
	"order_uuid" uuid PRIMARY KEY,
	"service_uuid" uuid NOT NULL,
	"starts_at" timestamp with time zone NOT NULL,
	"ends_at" timestamp with time zone NOT NULL,
	"aud_amount" integer NOT NULL,
	"credited" integer DEFAULT 0 NOT NULL,
	"closed" boolean DEFAULT false NOT NULL
);

ALTER TABLE "billing_services" ADD COLUMN "cancel_requested_at" timestamp with time zone;
CREATE INDEX "billing_paid_terms_service_idx" ON "billing_paid_terms" ("service_uuid");
ALTER TABLE "billing_paid_terms" ADD CONSTRAINT "billing_paid_terms_order_uuid_shop_orders_uuid_fkey" FOREIGN KEY ("order_uuid") REFERENCES "shop_orders"("uuid");
ALTER TABLE "billing_paid_terms" ADD CONSTRAINT "billing_paid_terms_service_uuid_billing_services_uuid_fkey" FOREIGN KEY ("service_uuid") REFERENCES "billing_services"("uuid");
INSERT INTO billing_paid_terms (order_uuid,service_uuid,starts_at,ends_at,aud_amount,closed)
SELECT b.uuid,b.uuid,b.starts_at,
       LEAST(b.paid_until, b.starts_at + CASE o.configuration->'terms'->>'period'
           WHEN '3_months' THEN interval '3 months' WHEN '6_months' THEN interval '6 months'
           WHEN '1_year' THEN interval '1 year' ELSE interval '30 days' END),
       LEAST(9999999, (COALESCE((o.configuration->'terms'->>'base_price')::bigint,0)
        + COALESCE((SELECT sum((item->>'price')::integer)
            FROM jsonb_array_elements(o.configuration->'terms'->'upgrades') AS item),0))
        * CASE o.configuration->'terms'->>'period'
            WHEN '3_months' THEN 3 WHEN '6_months' THEN 6 WHEN '1_year' THEN 12 ELSE 1 END),
       b.locked_at IS NOT NULL OR b.deleted_at IS NOT NULL
FROM billing_services b JOIN shop_orders o ON o.uuid=b.uuid
WHERE o.status='complete' AND o.configuration ? 'terms';
