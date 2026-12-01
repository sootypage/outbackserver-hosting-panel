CREATE TABLE "hosting_release_jobs" (
	"uuid" uuid PRIMARY KEY,
	"target" text NOT NULL,
	"tag" text NOT NULL,
	"image" text NOT NULL,
	"status" text NOT NULL,
	"created" timestamp with time zone DEFAULT now() NOT NULL,
	"updated" timestamp with time zone DEFAULT now() NOT NULL
);

CREATE UNIQUE INDEX "hosting_release_jobs_active_idx" ON "hosting_release_jobs" ("target") WHERE "status" IN ('queued', 'running');