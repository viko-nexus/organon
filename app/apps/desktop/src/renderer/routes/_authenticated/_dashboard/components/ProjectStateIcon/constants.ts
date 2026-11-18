import type { TaskProjectState } from "@organon/db/schema";

export const PROJECT_STATES: TaskProjectState[] = [
	"planned",
	"started",
	"paused",
	"completed",
	"canceled",
];
