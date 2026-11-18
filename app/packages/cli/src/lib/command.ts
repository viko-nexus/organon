import { createCommand } from "@organon/cli-framework";
import type { ApiClient } from "./api-client";
import type { OrganonConfig } from "./config";
import type { AuthSource } from "./resolve-auth";

export interface CliContext {
	api: ApiClient;
	config: OrganonConfig;
	bearer: string;
	authSource: AuthSource;
}

export const command = createCommand<CliContext>();
