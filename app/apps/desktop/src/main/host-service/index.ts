/**
 * Workspace Service — Desktop Entry Point
 *
 * Starts the host-service HTTP server on a port assigned by the coordinator.
 * The coordinator polls health.check to know when it's ready.
 */

import { serve } from "@hono/node-server";
import {
	captureFatalStartupError,
	createApp,
	detachFromLaunchDirectory,
	installProcessSafetyNet,
	installUpgradeSocketGuard,
	JwtApiAuthProvider,
	LocalGitCredentialProvider,
	PskHostAuthProvider,
	resolveBrowserBridgeFromEnv,
	startTerminalReaper,
	startVitalsLog,
} from "@organon/host-service";
import { initTerminalBaseEnvFromShell } from "@organon/host-service/terminal-env";
import { connectRelay } from "@organon/host-service/tunnel";
import { loadToken } from "lib/trpc/routers/auth/utils/auth-functions";
import {
	type HostServiceManifest,
	isProcessAlive,
	readManifest,
	shouldYieldManifest,
	writeManifest,
} from "main/lib/host-service-manifest";
import { pollHealthCheck } from "main/lib/host-service-utils";
import { env } from "./env";
import { createShutdown } from "./shutdown";

const WATCHDOG_INTERVAL_MS = 2_000;
const MANIFEST_RECLAIM_INTERVAL_MS = 15_000;

type Server = ReturnType<typeof serve>;

async function main(): Promise<void> {
	// Whatever directory the app was launched from can be deleted while this
	// host runs — a workspace worktree, most of all — and a process sitting in
	// a deleted directory cannot start a worker thread (HOST-SERVICE-5D).
	detachFromLaunchDirectory();

	// Install the parent watchdog before any awaits so a crash during
	// startup can still reap this child. `serverRef` / `disposeRef` are filled
	// in once serve() / createApp() return; shutdown handles both pre- and
	// post-bind states. Sequencing lives in ./shutdown.ts — see there for why
	// a plain process.exit() could leave this child orphaned forever.
	const serverRef: { current: Server | null } = { current: null };
	const disposeRef: { current: (() => Promise<void>) | null } = {
		current: null,
	};
	const recordUnfinishedChatsRef: { current: (() => void) | null } = {
		current: null,
	};
	let manifestReclaimTimer: NodeJS.Timeout | null = null;
	const shutdown = createShutdown({
		getServer: () => serverRef.current,
		getDispose: () => disposeRef.current,
		clearReclaimTimer: () => {
			if (manifestReclaimTimer) clearInterval(manifestReclaimTimer);
		},
		exit: (code) => process.exit(code),
		hardExit: () => process.kill(process.pid, "SIGKILL"),
	});

	process.on("SIGTERM", () => {
		recordUnfinishedChatsRef.current?.();
		shutdown("SIGTERM");
	});
	process.on("SIGINT", () => shutdown("SIGINT"));

	// Self-exit if our Electron parent dies without sending SIGTERM
	// (orphan reparenting to init/launchd). CLI-spawned host-services
	// don't set HOST_PARENT_PID and skip this.
	const parentPid = Number(process.env.HOST_PARENT_PID);
	if (Number.isInteger(parentPid) && parentPid > 1) {
		const interval = setInterval(() => {
			if (!isParentAlive(parentPid)) {
				clearInterval(interval);
				shutdown("parent-exit");
			}
		}, WATCHDOG_INTERVAL_MS);
		interval.unref();
	}

	await initTerminalBaseEnvFromShell();

	const authProvider = new JwtApiAuthProvider({
		// Read fresh from disk every time we need to mint a new JWT, so that
		// re-logins in the desktop renderer (which rewrites auth-token.enc)
		// are picked up without restarting the host-service child. Falls back
		// to the boot-time token if the file is missing for any reason.
		getSessionToken: async () => {
			const { token } = await loadToken();
			return token ?? env.AUTH_TOKEN;
		},
		apiUrl: env.ORGANON_API_URL,
	});

	const { app, injectWebSocket, api, db, dispose, recordUnfinishedChats } =
		createApp({
			config: {
				organizationId: env.ORGANIZATION_ID,
				dbPath: env.HOST_DB_PATH,
				cloudApiUrl: env.ORGANON_API_URL,
				githubApiUrl: env.ORGANON_GITHUB_API_URL,
				migrationsFolder: env.HOST_MIGRATIONS_FOLDER,
				allowedOrigins: [
					`http://localhost:${env.DESKTOP_VITE_PORT}`,
					`http://127.0.0.1:${env.DESKTOP_VITE_PORT}`,
				],
				browserBridge: resolveBrowserBridgeFromEnv(env),
				frontDoor: env.HOST_SERVICE_PUBLIC_ENDPOINT
					? {
							endpoint: env.HOST_SERVICE_PUBLIC_ENDPOINT,
							secret: env.HOST_SERVICE_SECRET,
						}
					: undefined,
			},
			providers: {
				auth: authProvider,
				hostAuth: new PskHostAuthProvider(env.HOST_SERVICE_SECRET),
				credentials: new LocalGitCredentialProvider(),
			},
		});
	disposeRef.current = dispose;
	recordUnfinishedChatsRef.current = recordUnfinishedChats;

	const startedAt = Date.now();
	const server = serve(
		{ fetch: app.fetch, port: env.HOST_SERVICE_PORT, hostname: "127.0.0.1" },
		(info: { port: number }) => {
			// Install only after the server is listening so startup throws still
			// reach `main().catch(...)` and exit with a non-zero code.
			installProcessSafetyNet();

			// Orphan reaping + port detection for terminals no renderer has attached.
			startTerminalReaper(db);
			startVitalsLog();

			// With the switch on, the Rust host claims the manifest (phase 13 step 7-8c-1).
			const rustManifest = process.env.ORGANON_NEXT_HOST_MANIFEST === "1";
			if (env.ORGANIZATION_ID && !rustManifest) {
				const manifest: HostServiceManifest = {
					pid: process.pid,
					endpoint:
						env.HOST_SERVICE_PUBLIC_ENDPOINT ?? `http://127.0.0.1:${info.port}`,
					authToken: env.HOST_SERVICE_SECRET,
					startedAt,
					organizationId: env.ORGANIZATION_ID,
				};
				void claimManifest(manifest).catch((error) => {
					console.error("[host-service] Failed to write manifest:", error);
				});
				// Yielding at boot must not be permanent: when the holder later
				// quits (removing its manifest) or dies, re-claim so the CLI's
				// routing table always names a live instance.
				manifestReclaimTimer = setInterval(() => {
					if (readManifest(manifest.organizationId)?.pid === process.pid) {
						return;
					}
					void claimManifest(manifest).catch(() => {});
				}, MANIFEST_RECLAIM_INTERVAL_MS);
				manifestReclaimTimer.unref();
			}

			if (env.RELAY_URL && env.ORGANIZATION_ID) {
				void connectRelay({
					api,
					relayUrl: env.RELAY_URL,
					localPort: info.port,
					organizationId: env.ORGANIZATION_ID,
					authProvider,
					hostServiceSecret: env.HOST_SERVICE_SECRET,
				});
			}
		},
	);
	serverRef.current = server;
	installUpgradeSocketGuard(server);
	injectWebSocket(server);
}

function isParentAlive(parentPid: number): boolean {
	try {
		process.kill(parentPid, 0);
		return process.ppid === parentPid;
	} catch {
		return false;
	}
}

// Same retrying probe the coordinator's adopt decision uses — a holder that
// is momentarily slow (mid-GC, DB migration) must not get its claim taken.
const MANIFEST_HOLDER_PROBE_TIMEOUT_MS = 2_500;

// The Rust front door starts once this host is healthy and answers within
// 10 s, or the desktop runs this host alone on another start.
const FRONT_DOOR_WAIT_MS = 15_000;

async function claimManifest(manifest: HostServiceManifest): Promise<void> {
	// Behind the front door the manifest names its port: claim it only once
	// that port answers, so the CLI never reads an address nothing serves.
	if (
		env.HOST_SERVICE_PUBLIC_ENDPOINT &&
		!(await pollHealthCheck(
			manifest.endpoint,
			manifest.authToken,
			FRONT_DOOR_WAIT_MS,
		))
	) {
		return;
	}
	const existing = readManifest(manifest.organizationId);
	const yieldToHolder = await shouldYieldManifest(existing, process.pid, {
		isAlive: isProcessAlive,
		probeHealthy: (endpoint, authToken) =>
			pollHealthCheck(endpoint, authToken, MANIFEST_HOLDER_PROBE_TIMEOUT_MS),
	});
	if (yieldToHolder) {
		console.warn(
			`[host-service] manifest for ${manifest.organizationId} held by live pid ${existing?.pid} at ${existing?.endpoint}; not claiming`,
		);
		return;
	}
	writeManifest(manifest);
}

void main().catch(async (error) => {
	console.error("[host-service] Failed to start:", error);
	await captureFatalStartupError(error);
	process.exit(1);
});
