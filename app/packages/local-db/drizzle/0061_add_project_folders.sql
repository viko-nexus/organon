CREATE TABLE `project_folder_assignments` (
	`project_id` text PRIMARY KEY NOT NULL,
	`folder_key` text NOT NULL,
	`updated_at` integer NOT NULL
);
--> statement-breakpoint
CREATE TABLE `project_folder_settings` (
	`folder_key` text PRIMARY KEY NOT NULL,
	`display_name` text,
	`is_collapsed` integer DEFAULT false NOT NULL,
	`updated_at` integer NOT NULL
);
