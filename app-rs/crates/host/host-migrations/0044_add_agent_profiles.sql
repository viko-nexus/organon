CREATE TABLE `agent_profiles` (
	`agent_id` text PRIMARY KEY NOT NULL,
	`sort_order` integer NOT NULL,
	`agent_json` text NOT NULL,
	`updated_at` integer NOT NULL,
	CONSTRAINT "agent_profiles_agent_json_valid" CHECK(json_valid("agent_profiles"."agent_json"))
);
