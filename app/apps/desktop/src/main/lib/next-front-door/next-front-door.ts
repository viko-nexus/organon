import path from "node:path";

/** The Rust front door's binary, shipped in `Resources/resources/bin` (D-60). */
export const FRONT_DOOR_BINARY = "organon-next-host";

/** Creating this file in the app home turns the front door off at the next start. */
export const FRONT_DOOR_OFF_FILE = "next-front-door-off";

/** Creating this file in the app home keeps terminals on host-service at the next start. */
export const NEXT_TERMINALS_OFF_FILE = "next-terminals-off";

/**
 * Creating this file in the app home starts the Rust host alone, with no
 * host-service behind it, at the next start (phase 13 7-8c-4). For E2E only
 * until 7-8c-0 is done.
 */
export const NEXT_HOST_ONLY_FILE = "next-host-only";

/**
 * What host-service and the front door get so the Rust host runs the
 * terminals (phase 13, 6-4d-4c), the pane layout ops (6-4e-1), which need
 * its terminals, the `/events` broadcasts (6-4e-5d), which its terminals
 * send, the workspace and session creates (6-4e-4) and restores (6-4e-6),
 * which need its terminals, the `fs:` watches of `/events` (6-4f), the
 * usage accounts and quota (6-3), the last host reads (6-5), a Rust chat's
 * pane tab and the close that ends its terminal (7-2), chats created without
 * host-service (7-3), the eight-chat cap's eviction (7-4), also for forks and
 * imports (phase 20 7-r2), chats started side
 * by side (7-5), the browser calls (7-6), the auth-token quarantine
 * (7-15), `/events` without host-service (7-7a), a new workspace's pull
 * request sync (7-7c), the attachment sweep (7-14), a create's first
 * agents and chats (7-13, 7-13b), the workspace delete and restore guard
 * (7-12), the workspace activity stamp (7-11a) and a Rust chat's binding
 * and ports written in Rust (7-11b), a chat launch's live model, effort
 * and Fast picks (phase 23 step 1d-4c, with the renderer's `live-model-options`),
 * the workspace AI naming job (7-10) and a shown chat's account (7-11c):
 * the switches, and the pty daemon's
 * script, which sits next to host-service's. Both read the same switches,
 * so a flag that host-service also reads is on or off on both sides. Empty
 * without the front door or with the off file, so host-service runs them as
 * before.
 */
export function nextTerminalsEnv({
	frontDoor,
	homeDir,
	hostScript,
	exists,
}: {
	frontDoor: boolean;
	homeDir: string;
	hostScript: string;
	exists: (file: string) => boolean;
}): Record<string, string> {
	if (!frontDoor || exists(path.join(homeDir, NEXT_TERMINALS_OFF_FILE))) {
		return {};
	}
	return {
		ORGANON_NEXT_TERMINALS: "1",
		ORGANON_NEXT_PANES: "1",
		ORGANON_NEXT_AGENTS_RUN: "1",
		ORGANON_NEXT_AGENT_RESUME: "1",
		ORGANON_NEXT_WORKSPACE_CLEANUP: "1",
		ORGANON_NEXT_EVENTS: "1",
		ORGANON_NEXT_WORKSPACE_CREATE: "1",
		ORGANON_NEXT_FILE_EVENTS: "1",
		ORGANON_NEXT_WORKSPACE_SESSION: "1",
		ORGANON_NEXT_WORKSPACE_RESTORE: "1",
		ORGANON_NEXT_USAGE: "1",
		ORGANON_NEXT_HOST_REST: "1",
		ORGANON_NEXT_HOST_REST_2: "1",
		ORGANON_NEXT_PANES_CHAT: "1",
		ORGANON_NEXT_CHAT_DIRECT: "1",
		ORGANON_NEXT_PARALLEL_START: "1",
		ORGANON_NEXT_CHAT_EVICT: "1",
		ORGANON_NEXT_FORK_IMPORT_EVICT: "1",
		ORGANON_NEXT_NO_NODE_FALLBACK: "1",
		ORGANON_NEXT_NODE_CHATLESS: "1",
		ORGANON_NEXT_BROWSER: "1",
		ORGANON_NEXT_AUTH_QUARANTINE: "1",
		ORGANON_NEXT_EVENTS_DIRECT: "1",
		ORGANON_NEXT_PR_CREATED: "1",
		ORGANON_NEXT_ATTACHMENT_SWEEP: "1",
		ORGANON_NEXT_FIRST_AGENTS: "1",
		ORGANON_NEXT_DESTROY_LOCK: "1",
		ORGANON_NEXT_ACTIVITY: "1",
		ORGANON_NEXT_CHAT_BINDINGS: "1",
		ORGANON_NEXT_LIVE_LAUNCH_OPTIONS: "1",
		ORGANON_NEXT_NAMING: "1",
		ORGANON_NEXT_SESSION_ACCOUNT: "1",
		ORGANON_NEXT_BOOT_BACKFILL: "1",
		ORGANON_NEXT_AUTH_UNDECIDED: "1",
		ORGANON_PTY_DAEMON_SCRIPT_PATH: path.join(
			path.dirname(hostScript),
			"pty-daemon.js",
		),
	};
}

/**
 * Whether a host-service respawn with no token to read reuses the last one
 * it started with (phase 13 7-16). The desktop runs it, with or without the
 * front door; the same off file turns it off, and `ORGANON_NEXT_AUTH_RESPAWN=1`
 * turns it on despite the file.
 */
export function authRespawnOn({
	homeDir,
	exists,
	env = process.env,
}: {
	homeDir: string;
	exists: (file: string) => boolean;
	env?: NodeJS.ProcessEnv;
}): boolean {
	return (
		env.ORGANON_NEXT_AUTH_RESPAWN === "1" ||
		!exists(path.join(homeDir, NEXT_TERMINALS_OFF_FILE))
	);
}

/**
 * How long the front door may take to answer `health.check` before host-service runs alone,
 * which lasts until the app reopens. A Mac that just woke can need more than 10 seconds.
 */
export const FRONT_DOOR_HEALTH_TIMEOUT_MS = 30_000;

/**
 * The front door to start in front of host-service, or null when host-service
 * runs alone: a build without the binary (one built without cargo), or the off
 * file in the app home. A dev app starts `ORGANON_DEV_FRONT_DOOR`, if set.
 */
export function resolveFrontDoor({
	isPackaged,
	resourcesPath,
	homeDir,
	exists,
	devBinary = process.env.ORGANON_DEV_FRONT_DOOR,
}: {
	isPackaged: boolean;
	resourcesPath: string;
	homeDir: string;
	exists: (file: string) => boolean;
	devBinary?: string;
}): string | null {
	if (!isPackaged) return devBinary || null;
	if (exists(path.join(homeDir, FRONT_DOOR_OFF_FILE))) return null;
	const binary = path.join(resourcesPath, "resources/bin", FRONT_DOOR_BINARY);
	return exists(binary) ? binary : null;
}

/**
 * The front door gets host-service's own environment, so both read the same
 * home, app folder, manifest folder, database and temporary folder; it listens
 * on the public port and hands the rest to host-service on its own port. The
 * chats it runs itself need Electron's Node and the app's `node_modules`, where
 * the ACP translators for Claude, Codex and pi are.
 */
export function frontDoorEnv(
	hostEnv: Record<string, string>,
	{
		publicPort,
		hostPort,
		nodePath,
		appPath,
	}: {
		publicPort: number;
		hostPort: number;
		nodePath: string;
		appPath: string;
	},
): Record<string, string> {
	const env: Record<string, string> = {
		...hostEnv,
		ORGANON_NEXT_HOST_PORT: String(publicPort),
		ORGANON_NEXT_UPSTREAM: `http://127.0.0.1:${hostPort}`,
		ORGANON_NEXT_NODE: nodePath,
		ORGANON_NEXT_NODE_MODULES: path.join(appPath, "node_modules"),
	};
	delete env.ELECTRON_RUN_AS_NODE;
	return env;
}

/**
 * Whether the Rust host is to run alone (7-8c-4). The coordinator does so
 * only when it has a front door binary to run.
 */
export function hostOnlyOn({
	homeDir,
	exists,
}: {
	homeDir: string;
	exists: (file: string) => boolean;
}): boolean {
	return exists(path.join(homeDir, NEXT_HOST_ONLY_FILE));
}

/**
 * `frontDoorEnv` for the Rust host alone: no upstream, which it refuses
 * together with `ORGANON_NEXT_HOST_ONLY`, and it writes the manifest and
 * migrates the database itself.
 */
export function hostOnlyEnv(
	hostEnv: Record<string, string>,
	options: { publicPort: number; nodePath: string; appPath: string },
): Record<string, string> {
	const env = frontDoorEnv(hostEnv, { ...options, hostPort: 0 });
	delete env.ORGANON_NEXT_UPSTREAM;
	return {
		...env,
		ORGANON_NEXT_HOST_ONLY: "1",
		ORGANON_NEXT_HOST_MANIFEST: "1",
		ORGANON_NEXT_SELF_START: "1",
	};
}
