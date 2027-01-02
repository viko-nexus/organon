import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { app } from "electron";
import { ORGANON_HOME_DIR } from "./app-environment";
import { resolveHostBinary } from "./next-front-door";

/** The host waits up to 6 s for the hosts, then 3 s probe and 3 + 3 s per daemon. */
const STOP_TIMEOUT_MS = 14_000;

export interface StopPtyDaemonsDeps {
	hostBinary: () => string;
	home: string;
	run: (file: string, args: string[], timeoutMs: number) => Promise<void>;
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
	run: (file, args, timeoutMs) =>
		new Promise((resolve, reject) => {
			execFile(file, args, { timeout: timeoutMs }, (error) =>
				error ? reject(error) : resolve(),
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
		await deps.run(
			deps.hostBinary(),
			[
				"stop-daemons",
				`--home=${deps.home}`,
				...stoppedHostServicePids.map((pid) => `--wait-pid=${pid}`),
			],
			STOP_TIMEOUT_MS,
		);
	} catch (error) {
		deps.logError("[quit] pty-daemon stop failed:", error);
	}
}
