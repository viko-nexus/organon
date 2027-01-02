import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { app } from "electron";
import { ORGANON_HOME_DIR } from "./app-environment";
import { resolveHostBinary } from "./next-front-door";

export interface StopPtyDaemonsDeps {
	hostBinary: () => string;
	home: string;
	run: (file: string, args: string[]) => Promise<void>;
	logError: (message: string, error: unknown) => void;
}

const defaultDeps: StopPtyDaemonsDeps = {
	hostBinary: () =>
		resolveHostBinary({
			isPackaged: app.isPackaged,
			resourcesPath: process.resourcesPath,
			appPath: app.getAppPath(),
			exists: existsSync,
		}),
	home: ORGANON_HOME_DIR,
	// No timeout of its own: quit-sequence bounds the wait, and the child outlives
	// the app, so it can still remove the manifests after the quit.
	run: (file, args) =>
		new Promise((resolve, reject) => {
			const child = spawn(file, args, { stdio: ["ignore", "ignore", "pipe"] });
			let stderr = "";
			child.stderr.on("data", (chunk) => {
				stderr += chunk;
			});
			child.on("error", reject);
			child.on("exit", (code) =>
				code === 0
					? resolve()
					: reject(new Error(stderr.trim() || `stop-daemons exited ${code}`)),
			);
		}),
	logError: (message, error) => console.error(message, error),
};

/**
 * Quit Completely: the Rust host's `stop-daemons` kills every pty-daemon and
 * the terminals it owns (phase 33-6). It first waits for the stopped hosts to
 * exit, since a live host respawns a daemon that dies, and leaves a daemon
 * whose host still runs (another app instance) alone. An update install never
 * calls this, so shells survive the update.
 */
export async function stopPtyDaemons(
	stoppedHostServicePids: number[],
	overrides: Partial<StopPtyDaemonsDeps> = {},
): Promise<void> {
	const deps = { ...defaultDeps, ...overrides };
	try {
		await deps.run(deps.hostBinary(), [
			"stop-daemons",
			`--home=${deps.home}`,
			...stoppedHostServicePids.map((pid) => `--wait-pid=${pid}`),
		]);
	} catch (error) {
		deps.logError("[quit] pty-daemon stop failed:", error);
	}
}
