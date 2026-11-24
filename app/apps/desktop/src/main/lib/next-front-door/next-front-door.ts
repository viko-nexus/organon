import path from "node:path";

/** The Rust front door's binary, shipped in `Resources/resources/bin` (D-60). */
export const FRONT_DOOR_BINARY = "organon-next-host";

/** Creating this file in the app home turns the front door off at the next start. */
export const FRONT_DOOR_OFF_FILE = "next-front-door-off";

/** How long the front door may take to answer `health.check` before host-service runs alone. */
export const FRONT_DOOR_HEALTH_TIMEOUT_MS = 10_000;

/**
 * The front door to start in front of host-service, or null when host-service
 * runs alone: a build without the binary (dev, or one built without cargo), or
 * the off file in the app home.
 */
export function resolveFrontDoor({
	isPackaged,
	resourcesPath,
	homeDir,
	exists,
}: {
	isPackaged: boolean;
	resourcesPath: string;
	homeDir: string;
	exists: (file: string) => boolean;
}): string | null {
	if (!isPackaged) return null;
	if (exists(path.join(homeDir, FRONT_DOOR_OFF_FILE))) return null;
	const binary = path.join(resourcesPath, "resources/bin", FRONT_DOOR_BINARY);
	return exists(binary) ? binary : null;
}

/**
 * The front door gets host-service's own environment, so both read the same
 * home, app folder, manifest folder, database and temporary folder; it listens
 * on the public port and hands the rest to host-service on its own port.
 */
export function frontDoorEnv(
	hostEnv: Record<string, string>,
	{ publicPort, hostPort }: { publicPort: number; hostPort: number },
): Record<string, string> {
	const env: Record<string, string> = {
		...hostEnv,
		ORGANON_NEXT_HOST_PORT: String(publicPort),
		ORGANON_NEXT_UPSTREAM: `http://127.0.0.1:${hostPort}`,
	};
	delete env.ELECTRON_RUN_AS_NODE;
	return env;
}
