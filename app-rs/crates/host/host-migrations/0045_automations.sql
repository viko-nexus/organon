CREATE TABLE `automation_prompt_versions` (
	`id` text PRIMARY KEY NOT NULL,
	`automation_id` text NOT NULL,
	`author_user_id` text NOT NULL,
	`window_bucket` integer NOT NULL,
	`content` text NOT NULL,
	`content_hash` text NOT NULL,
	`source` text NOT NULL,
	`restored_from_version_id` text,
	`started_at` integer NOT NULL,
	`updated_at` integer NOT NULL,
	FOREIGN KEY (`automation_id`) REFERENCES `automations`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE UNIQUE INDEX `automation_prompt_versions_bucket_uniq` ON `automation_prompt_versions` (`automation_id`,`author_user_id`,`window_bucket`) WHERE source <> 'restore';--> statement-breakpoint
CREATE INDEX `automation_prompt_versions_automation_idx` ON `automation_prompt_versions` (`automation_id`,`updated_at`);--> statement-breakpoint
CREATE TABLE `automation_runs` (
	`id` text PRIMARY KEY NOT NULL,
	`automation_id` text NOT NULL,
	`title` text NOT NULL,
	`trigger_id` text,
	`scheduled_for` integer,
	`host_id` text,
	`v2_workspace_id` text,
	`session_kind` text,
	`chat_session_id` text,
	`terminal_session_id` text,
	`status` text NOT NULL,
	`error` text,
	`error_code` text,
	`dispatched_at` integer,
	`created_at` integer NOT NULL,
	FOREIGN KEY (`automation_id`) REFERENCES `automations`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE UNIQUE INDEX `automation_runs_schedule_dedup_idx` ON `automation_runs` (`automation_id`,`scheduled_for`) WHERE scheduled_for IS NOT NULL;--> statement-breakpoint
CREATE INDEX `automation_runs_history_idx` ON `automation_runs` (`automation_id`,`created_at`);--> statement-breakpoint
CREATE INDEX `automation_runs_created_at_idx` ON `automation_runs` (`created_at`);--> statement-breakpoint
CREATE INDEX `automation_runs_status_idx` ON `automation_runs` (`status`);--> statement-breakpoint
CREATE TABLE `automation_triggers` (
	`id` text PRIMARY KEY NOT NULL,
	`automation_id` text NOT NULL,
	`kind` text NOT NULL,
	`config` text NOT NULL,
	`next_run_at` integer,
	`created_at` integer NOT NULL,
	`updated_at` integer NOT NULL,
	FOREIGN KEY (`automation_id`) REFERENCES `automations`(`id`) ON UPDATE no action ON DELETE cascade
);
--> statement-breakpoint
CREATE INDEX `automation_triggers_automation_idx` ON `automation_triggers` (`automation_id`);--> statement-breakpoint
CREATE INDEX `automation_triggers_next_run_at_idx` ON `automation_triggers` (`next_run_at`);--> statement-breakpoint
CREATE TABLE `automations` (
	`id` text PRIMARY KEY NOT NULL,
	`organization_id` text NOT NULL,
	`owner_user_id` text NOT NULL,
	`name` text NOT NULL,
	`prompt` text NOT NULL,
	`agent` text NOT NULL,
	`target_host_id` text,
	`v2_project_id` text,
	`v2_workspace_id` text,
	`tags` text NOT NULL,
	`group_name` text,
	`continue_agent_session` integer DEFAULT false NOT NULL,
	`reuse_workspace` integer DEFAULT false NOT NULL,
	`enabled` integer DEFAULT true NOT NULL,
	`archived_at` integer,
	`created_at` integer NOT NULL,
	`updated_at` integer NOT NULL
);
--> statement-breakpoint
CREATE INDEX `automations_archived_at_idx` ON `automations` (`archived_at`);--> statement-breakpoint
CREATE TABLE `host_imports` (
	`name` text PRIMARY KEY NOT NULL,
	`imported_at` integer NOT NULL,
	`counts_json` text NOT NULL
);
