import { createEnv } from "@t3-oss/env-core";
import { z } from "zod";

export const env = createEnv({
	server: {
		AUTH_TOKEN: z.string().min(1),
		ORGANON_API_URL: z.string().url(),
		HOST_DB_PATH: z.string().min(1),
		HOST_MIGRATIONS_FOLDER: z.string().min(1),
		HOST_SERVICE_SECRET: z.string().min(1),
		HOST_SERVICE_PORT: z.coerce.number().int().positive(),
		ORGANIZATION_ID: z.string().min(1),
		DESKTOP_VITE_PORT: z.coerce.number().int().positive(),
		RELAY_URL: z.string().url().optional(),
		/** Test-only: the GitHub API Octokit calls, so a replay can serve a fake one. */
		ORGANON_GITHUB_API_URL: z.string().url().optional(),
		BROWSER_BRIDGE_URL: z.string().url().optional(),
		BROWSER_BRIDGE_SECRET: z.string().min(1).optional(),
		// Set when the Rust front door owns the public port: clients reach this
		// host through it, so the manifest names it.
		HOST_SERVICE_PUBLIC_ENDPOINT: z.string().url().optional(),
	},
	runtimeEnv: process.env,
	emptyStringAsUndefined: true,
});
