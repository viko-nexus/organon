import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { closeSync, existsSync } from "node:fs";
import { createServer } from "node:net";
import { dirname, join } from "node:path";
import { resolveAppHomeDir } from "@organon/agent-setup/paths";
import { CANONICAL_URLS } from "@organon/shared/constants";
import { HOST_INSTALL_SOURCE_ENV } from "@organon/shared/host-version";
import {
	MAX_HOST_LOG_BYTES,
	openRotatingLogFd,
} from "@organon/shared/rotating-log";
import type { ApiClient } from "../api-client";
import { env, isDesktopBundled } from "../env";
import {
	ensureManifestDir,
	type HostServiceManifest,
	hostDbPath,
	hostServiceLogPath,
	writeManifest,
} from "./manifest";
import { getRelayUrl } from "./relay-url";

const HEALTH_POLL_INTERVAL_MS = 200;
// The Rust host answers only after its database backup and migrations, as the desktop allows.
const HEALTH_POLL_TIMEOUT_MS = 10 * 60_000;

export interface SpawnHostOptions {
	organizationId: string;
	sessionToken: string;
	authConfigPath?: string;
	api: ApiClient;
	port?: number;
	daemon: boolean;
	autoUpdate?: boolean;
}

export interface HostExit {
	code: number | null;
	signal: NodeJS.Signals | null;
}

export interface SpawnHostResult {
	pid: number;
	port: number;
	secret: string;
	exited: Promise<HostExit>;
}

export function describeHostExit(exit: HostExit): string {
	if (exit.signal) return `killed by ${exit.signal}`;
	return `exit code ${exit.code ?? "unknown"}`;
}

async function findFreePort(): Promise<number> {
	return new Promise((resolve, reject) => {
		const server = createServer();
		server.listen(0, "127.0.0.1", () => {
			const addr = server.address();
			if (addr && typeof addr === "object") {
				const { port } = addr;
				server.close(() => resolve(port));
			} else {
				server.close(() => reject(new Error("Could not get port")));
			}
		});
		server.on("error", reject);
	});
}

async function pollHealth(
	port: number,
	secret: string,
	hasExited: () => boolean,
): Promise<boolean> {
	const deadline = Date.now() + HEALTH_POLL_TIMEOUT_MS;
	while (Date.now() < deadline && !hasExited()) {
		try {
			const controller = new AbortController();
			const timeout = setTimeout(() => controller.abort(), 2_000);
			const res = await fetch(`http://127.0.0.1:${port}/trpc/health.check`, {
				signal: controller.signal,
				headers: { Authorization: `Bearer ${secret}` },
			});
			clearTimeout(timeout);
			if (res.ok) return true;
		} catch {
			// not ready
		}
		await new Promise((r) => setTimeout(r, HEALTH_POLL_INTERVAL_MS));
	}
	return false;
}

/**
 * Resolve the sibling `organon-host` binary: the Rust host (D-130), shipped
 * for the dist's target in the same bin/ directory as the CLI. In dev
 * (`bun run dev`), allow override via ORGANON_HOST_BIN env var.
 */
function resolveHostBinary(): string {
	if (process.env.ORGANON_HOST_BIN) return process.env.ORGANON_HOST_BIN;
	const cliBin = process.execPath;
	return join(dirname(cliBin), "organon-host");
}

/**
 * A path in the dist (`<bundle>/bin/organon` → `<bundle>/...`), unless the
 * environment names it: dev runs have no dist around them.
 */
function bundlePath(key: string, ...parts: string[]): string {
	const override = process.env[key];
	if (override) return override;
	const bundleRoot = dirname(dirname(process.execPath));
	return join(bundleRoot, ...parts);
}

/**
 * The Rust host's own environment, as the desktop gives it (`hostEnv` in
 * apps/desktop): its port, the Node that runs the pty daemon and the ACP
 * translators of Claude and Codex, and both databases' migrations.
 */
function rustHostEnv(port: number): Record<string, string> {
	return {
		ORGANON_NEXT_HOST_PORT: String(port),
		ORGANON_NEXT_NODE: bundlePath("ORGANON_NEXT_NODE", "lib", "node"),
		ORGANON_NEXT_NODE_MODULES: bundlePath(
			"ORGANON_NEXT_NODE_MODULES",
			"lib",
			"node_modules",
		),
		ORGANON_PTY_DAEMON_SCRIPT_PATH: bundlePath(
			"ORGANON_PTY_DAEMON_SCRIPT_PATH",
			"lib",
			"pty-daemon.js",
		),
		HOST_MIGRATIONS_FOLDER: bundlePath(
			"HOST_MIGRATIONS_FOLDER",
			"share",
			"migrations",
		),
		ORGANON_CHAT_V3_MIGRATIONS: bundlePath(
			"ORGANON_CHAT_V3_MIGRATIONS",
			"lib",
			"chat-migrations",
		),
	};
}

export async function spawnHostService(
	options: SpawnHostOptions,
	spawnProcess: typeof spawn = spawn,
): Promise<SpawnHostResult> {
	const hostBin = resolveHostBinary();
	if (!existsSync(hostBin)) {
		if (isDesktopBundled()) {
			throw new Error(
				`\`organon start\` is not available in the CLI bundled with the Organon desktop app; the app runs the host service itself. For headless use, install the standalone CLI: curl -fsSL ${CANONICAL_URLS.MARKETING}/cli/install.sh | sh`,
			);
		}
		throw new Error(
			`organon-host binary not found at ${hostBin}. Set ORGANON_HOST_BIN to override.`,
		);
	}

	const port = options.port ?? (await findFreePort());
	const secret = randomBytes(32).toString("hex");
	const relayUrl = await getRelayUrl(options.api);

	// Daemon output goes to the same per-org host-service.log the desktop
	// writes — with stdio ignored, a failed cloud registration was logged
	// nowhere on CLI-only installs (issue #6415).
	if (options.daemon) ensureManifestDir(options.organizationId);
	const logFd = options.daemon
		? openRotatingLogFd(
				hostServiceLogPath(options.organizationId),
				MAX_HOST_LOG_BYTES,
			)
		: -1;
	const child = spawnProcess(hostBin, ["serve"], {
		stdio: options.daemon
			? logFd === -1
				? "ignore"
				: ["ignore", logFd, logFd]
			: "inherit",
		detached: options.daemon,
		env: {
			...process.env,
			ORGANIZATION_ID: options.organizationId,
			AUTH_TOKEN: options.sessionToken,
			...(options.authConfigPath
				? { ORGANON_AUTH_CONFIG_PATH: options.authConfigPath }
				: {}),
			ORGANON_API_URL: env.ORGANON_API_URL,
			RELAY_URL: relayUrl,
			PORT: String(port),
			HOST_SERVICE_PORT: String(port),
			HOST_SERVICE_SECRET: secret,
			HOST_DB_PATH: hostDbPath(options.organizationId),
			...rustHostEnv(port),
			// A standalone install can replace itself in place (system.update);
			// the host reports this so clients offer the right action.
			[HOST_INSTALL_SOURCE_ENV]: "cli",
			ORGANON_HOST_AUTO_UPDATE: String(options.autoUpdate ?? false),
			// The desktop injects this into hosts it spawns
			// (host-service-coordinator.ts); without it the host's PTYs get no
			// ORGANON_HOME_DIR and every managed agent hook self-disables on
			// its own guard (#6254).
			ORGANON_HOME_DIR: resolveAppHomeDir(),
		},
	});

	let hasExited = false;
	const exited = new Promise<HostExit>((resolve) => {
		child.once("exit", (code, signal) => {
			hasExited = true;
			resolve({ code, signal });
		});
	});

	if (logFd !== -1) {
		try {
			closeSync(logFd);
		} catch {}
	}

	if (!child.pid) {
		throw new Error("Failed to spawn the Organon host");
	}

	const healthy = await pollHealth(port, secret, () => hasExited);
	if (!healthy) {
		child.kill("SIGTERM");
		throw new Error(
			`Host service failed to start within ${HEALTH_POLL_TIMEOUT_MS}ms`,
		);
	}

	const manifest: HostServiceManifest = {
		pid: child.pid,
		endpoint: `http://127.0.0.1:${port}`,
		authToken: secret,
		startedAt: Date.now(),
		organizationId: options.organizationId,
	};
	try {
		writeManifest(manifest);
	} catch (error) {
		child.kill("SIGTERM");
		throw error;
	}

	if (options.daemon) {
		child.unref();
	}

	return { pid: child.pid, port, secret, exited };
}
