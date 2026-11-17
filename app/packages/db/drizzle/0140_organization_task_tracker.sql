CREATE TYPE "auth"."task_tracker" AS ENUM('organon', 'linear');--> statement-breakpoint
ALTER TABLE "auth"."organizations" ADD COLUMN "task_tracker" "auth"."task_tracker" DEFAULT 'organon' NOT NULL;