CREATE TABLE "discord_channels" (
	"event" text PRIMARY KEY,
	"channel_id" text NOT NULL
);

CREATE TABLE "discord_links" (
	"discord_id" text PRIMARY KEY,
	"user_uuid" uuid NOT NULL,
	"api_key" text NOT NULL
);

CREATE TABLE "discord_notifications" (
	"event" text,
	"reference" uuid,
	"channel_id" text NOT NULL,
	"attempts" integer DEFAULT 0 NOT NULL,
	"next_attempt" timestamp with time zone DEFAULT now() NOT NULL,
	CONSTRAINT "discord_notifications_pkey" PRIMARY KEY("event","reference")
);

CREATE TABLE "discord_pairings" (
	"code" uuid PRIMARY KEY,
	"discord_id" text NOT NULL UNIQUE,
	"expires" timestamp with time zone NOT NULL
);

CREATE TABLE "service_availability_days" (
	"service" text,
	"day" date,
	"checked_at" timestamp with time zone NOT NULL,
	"status" text NOT NULL,
	"online" integer DEFAULT 0 NOT NULL,
	"offline" integer DEFAULT 0 NOT NULL,
	CONSTRAINT "service_availability_days_pkey" PRIMARY KEY("service","day")
);

CREATE TABLE "support_messages" (
	"uuid" uuid PRIMARY KEY,
	"ticket_uuid" uuid NOT NULL,
	"body" text NOT NULL,
	"staff" boolean NOT NULL,
	"created" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE "support_tickets" (
	"uuid" uuid PRIMARY KEY,
	"user_uuid" uuid NOT NULL,
	"subject" text NOT NULL,
	"closed" boolean DEFAULT false NOT NULL,
	"created" timestamp with time zone DEFAULT now() NOT NULL,
	"updated" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE INDEX "discord_notifications_due_idx" ON "discord_notifications" ("next_attempt");
CREATE INDEX "support_messages_ticket_idx" ON "support_messages" ("ticket_uuid","created");
CREATE INDEX "support_tickets_user_idx" ON "support_tickets" ("user_uuid","updated");
ALTER TABLE "support_messages" ADD CONSTRAINT "support_messages_ticket_uuid_support_tickets_uuid_fkey" FOREIGN KEY ("ticket_uuid") REFERENCES "support_tickets"("uuid") ON DELETE CASCADE;