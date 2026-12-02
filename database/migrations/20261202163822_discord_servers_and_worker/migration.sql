CREATE TABLE "discord_worker_state" (
	"id" integer PRIMARY KEY,
	"version" text NOT NULL,
	"status" text NOT NULL,
	"checked_at" timestamp with time zone NOT NULL
);

ALTER TABLE "discord_channels" ADD COLUMN "guild_id" text DEFAULT '';
ALTER TABLE "discord_notifications" ADD COLUMN "guild_id" text DEFAULT '';
ALTER TABLE "discord_notifications" DROP CONSTRAINT "discord_notifications_pkey";
ALTER TABLE "discord_notifications" ADD PRIMARY KEY ("guild_id","event","reference");
ALTER TABLE "discord_channels" DROP CONSTRAINT "discord_channels_pkey";
ALTER TABLE "discord_channels" ADD PRIMARY KEY ("guild_id","event");