import path from "node:path";

/** The Rust host's binary, shipped in `Resources/resources/bin` (D-60). */
export const FRONT_DOOR_BINARY = "organon-next-host";

/** The Rust host exits with this code when its database refuses a migration (R3). */
export const HOST_MIGRATION_FAILED_EXIT_CODE = 78;

/** Its exit code when it could not migrate for a reason that may pass (busy, disk full). */
export const HOST_MIGRATION_RETRY_EXIT_CODE = 75;

/**
 * How long the Rust host may take to answer `health.check` while it runs. It answers only once
 * its database is backed up and migrated, which takes minutes for a large database on a slow
 * disk (QA2 L-2 on #684). A host that exits is noticed at once, not at the end of this.
 */
export const HOST_START_TIMEOUT_MS = 10 * 60_000;

/** The build has no Rust host to start: shown to the user, not retried. */
export class HostBinaryMissingError extends Error {
	constructor(readonly binaryPath: string) {
		super(`The Organon host is missing: ${binaryPath}`);
	}
}

/**
 * The Rust host to start: the shipped binary, or in a dev app `ORGANON_DEV_FRONT_DOOR` and else
 * the debug build in `app-rs/target`. Throws `HostBinaryMissingError` when it is not there.
 */
export function resolveHostBinary({
	isPackaged,
	resourcesPath,
	appPath,
	exists,
	devBinary = process.env.ORGANON_DEV_FRONT_DOOR,
}: {
	isPackaged: boolean;
	resourcesPath: string;
	appPath: string;
	exists: (file: string) => boolean;
	devBinary?: string;
}): string {
	const binary = isPackaged
		? path.join(resourcesPath, "resources/bin", FRONT_DOOR_BINARY)
		: devBinary ||
			path.join(appPath, "../../../app-rs/target/debug", FRONT_DOOR_BINARY);
	if (!exists(binary)) throw new HostBinaryMissingError(binary);
	return binary;
}

/**
 * The Rust host's environment: the desktop's host environment, its public port, Electron's Node
 * and the app's `node_modules` for the ACP translators of Claude and Codex, and the pty daemon's
 * script, which it runs on that Node.
 */
export function hostEnv(
	base: Record<string, string>,
	{
		port,
		nodePath,
		appPath,
		ptyDaemonScript,
	}: {
		port: number;
		nodePath: string;
		appPath: string;
		ptyDaemonScript: string;
	},
): Record<string, string> {
	return {
		...base,
		ORGANON_NEXT_HOST_PORT: String(port),
		ORGANON_NEXT_NODE: nodePath,
		ORGANON_NEXT_NODE_MODULES: path.join(appPath, "node_modules"),
		ORGANON_PTY_DAEMON_SCRIPT_PATH: ptyDaemonScript,
	};
}
