import { spawn } from "node:child_process";
import { accessSync, constants, mkdirSync, openSync } from "node:fs";
import { delimiter, join } from "node:path";
import { app } from "electron";
import { getShellEnvironment } from "lib/trpc/routers/utils/shell-env";
import { NINE_ROUTER_URL } from "shared/nine-router";
import { appState } from "../app-state";
import { createNineRouterService } from "./nine-router-service";

function findOnPath(name: string, path: string | undefined): string | null {
	for (const dir of (path ?? "").split(delimiter)) {
		if (!dir) continue;
		const candidate = join(dir, name);
		try {
			accessSync(candidate, constants.X_OK);
			return candidate;
		} catch {}
	}
	return null;
}

async function isRunning(): Promise<boolean> {
	try {
		await fetch(`${NINE_ROUTER_URL}/v1/models`, {
			signal: AbortSignal.timeout(1_000),
		});
		return true;
	} catch {
		return false;
	}
}

// The login shell's env: its PATH finds `9router` and the Node its
// `#!/usr/bin/env node` line needs (nvm installs both outside the app's PATH).
let shellEnv: Record<string, string> = {};

export const nineRouter = createNineRouterService({
	autoStart: () => appState.data.nineRouterState.autoStart,
	resolveBinary: async () => {
		shellEnv = await getShellEnvironment();
		return findOnPath("9router", shellEnv.PATH);
	},
	isRunning,
	spawn: (binary, args) => {
		const logDir = join(app.getPath("userData"), "logs");
		mkdirSync(logDir, { recursive: true });
		const log = openSync(join(logDir, "9router.log"), "a");
		const child = spawn(binary, args, {
			env: { ...process.env, ...shellEnv },
			stdio: ["ignore", log, log],
		});
		child.on("error", (error) =>
			console.warn("[9router] could not start", error),
		);
		return { kill: () => child.kill("SIGTERM") };
	},
});

export function initNineRouter(): void {
	void nineRouter.ensureStarted().catch((error: unknown) => {
		console.warn("[9router] start failed", error);
	});
	app.on("before-quit", () => nineRouter.stop());
}
