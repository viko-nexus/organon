import { chmodSync, existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import {
	resolveAppHomeDir,
	resolveUserHomeDir,
} from "@organon/agent-setup/paths";
import { getWorkspaceName } from "shared/env.shared";

const workspace = getWorkspaceName();
if (workspace && !process.env.ORGANON_HOME_DIR?.trim()) {
	process.env.ORGANON_HOME_DIR = join(
		resolveUserHomeDir(),
		`.organon-${workspace}`,
	);
}
process.env.ORGANON_HOME_DIR = resolveAppHomeDir();

export const ORGANON_HOME_DIR = process.env.ORGANON_HOME_DIR;

export const ORGANON_HOME_DIR_MODE = 0o700;
export const ORGANON_SENSITIVE_FILE_MODE = 0o600;

export function ensureOrganonHomeDirExists(): void {
	if (!existsSync(ORGANON_HOME_DIR)) {
		mkdirSync(ORGANON_HOME_DIR, {
			recursive: true,
			mode: ORGANON_HOME_DIR_MODE,
		});
	}

	// Best-effort repair if the directory already existed with weak permissions.
	try {
		chmodSync(ORGANON_HOME_DIR, ORGANON_HOME_DIR_MODE);
	} catch (error) {
		console.warn(
			"[app-environment] Failed to chmod Organon home dir (best-effort):",
			ORGANON_HOME_DIR,
			error,
		);
	}
}

// For lowdb - use our own path instead of app.getPath("userData")
export const APP_STATE_PATH = join(ORGANON_HOME_DIR, "app-state.json");

// Window geometry state (separate from UI state - main process only, sync I/O)
export const WINDOW_STATE_PATH = join(ORGANON_HOME_DIR, "window-state.json");
