import type { TaskProjectState } from "@organon/db/schema";

export interface ProjectsSearch {
	status?: TaskProjectState[];
	leads?: string[];
}
