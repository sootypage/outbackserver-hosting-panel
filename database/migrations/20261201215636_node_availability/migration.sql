CREATE TABLE "node_availability_days" (
	"node_uuid" uuid,
	"day" date,
	"online" integer DEFAULT 0 NOT NULL,
	"offline" integer DEFAULT 0 NOT NULL,
	"maintenance" integer DEFAULT 0 NOT NULL,
	CONSTRAINT "node_availability_days_pkey" PRIMARY KEY("node_uuid","day")
);

CREATE TABLE "node_availability" (
	"node_uuid" uuid PRIMARY KEY,
	"checked_at" timestamp with time zone NOT NULL,
	"status" text NOT NULL
);

CREATE INDEX "node_availability_days_day_idx" ON "node_availability_days" ("day");
ALTER TABLE "node_availability_days" ADD CONSTRAINT "node_availability_days_node_uuid_nodes_uuid_fkey" FOREIGN KEY ("node_uuid") REFERENCES "nodes"("uuid") ON DELETE CASCADE;
ALTER TABLE "node_availability" ADD CONSTRAINT "node_availability_node_uuid_nodes_uuid_fkey" FOREIGN KEY ("node_uuid") REFERENCES "nodes"("uuid") ON DELETE CASCADE;