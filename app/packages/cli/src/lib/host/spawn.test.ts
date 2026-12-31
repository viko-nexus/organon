import { afterAll, afterEach, describe, expect, mock, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { ApiClient } from "../api-client";
import { getOrganonConfigPath } from "../config";
import { hostServiceLogPath } from "./manifest";
import {
	describeHostExit,
	type SpawnHostOptions,
	spawnHostService,
} from "./spawn";

const originalFetch = globalThis.fetch;
const originalOrganonHomeDir = process.env.ORGANON_HOME_DIR;
const originalHostBin = process.env.ORGANON_HOST_BIN;
const tempHome = mkdtempSync(join(tmpdir(), "organon-cli-spawn-"));
const hostBin = join(tempHome, "organon-host");

process.env.ORGANON_HOME_DIR = tempHome;
process.env.ORGANON_HOST_BIN = hostBin;
writeFileSync(hostBin, "");

type SpawnOptions = {
	env?: NodeJS.ProcessEnv;
	detached?: boolean;
	stdio?: unknown;
};

const spawnCalls: Array<{
	command: string;
	args: string[];
	options: SpawnOptions;
}> = [];

type ExitListener = (code: number | null, signal: string | null) => void;
const exitListeners: ExitListener[] = [];

const spawnMock = mock(
	(command: string, args: string[], options: SpawnOptions) => {
		spawnCalls.push({ command, args, options });
		return {
			pid: 12345,
			kill: mock(() => undefined),
			unref: mock(() => undefined),
			once: (event: string, listener: ExitListener) => {
				if (event === "exit") exitListeners.push(listener);
			},
		};
	},
);

function spawnHost(options: SpawnHostOptions) {
	return spawnHostService(options, spawnMock as never);
}

function createApi(): ApiClient {
	return {
		analytics: {
			featureFlagPayload: {
				query: async () => null,
			},
		},
	} as unknown as ApiClient;
}

afterEach(() => {
	spawnCalls.length = 0;
	exitListeners.length = 0;
	spawnMock.mockClear();
	globalThis.fetch = originalFetch;
});

afterAll(() => {
	rmSync(tempHome, { recursive: true, force: true });
	if (originalOrganonHomeDir === undefined) {
		delete process.env.ORGANON_HOME_DIR;
	} else {
		process.env.ORGANON_HOME_DIR = originalOrganonHomeDir;
	}
	if (originalHostBin === undefined) {
		delete process.env.ORGANON_HOST_BIN;
	} else {
		process.env.ORGANON_HOST_BIN = originalHostBin;
	}
});

describe("spawnHostService", () => {
	test("reports missing organon-host with an override hint", async () => {
		process.env.ORGANON_HOST_BIN = join(tempHome, "missing-host");
		try {
			await expect(
				spawnHost({
					organizationId: "00000000-0000-0000-0000-000000000001",
					sessionToken: "session-token",
					api: createApi(),
					port: 54879,
					daemon: true,
				}),
			).rejects.toThrow(/organon-host binary not found .* ORGANON_HOST_BIN/);
		} finally {
			process.env.ORGANON_HOST_BIN = hostBin;
		}
	});

	test("explains desktop-bundled CLI cannot run the host service", async () => {
		process.env.ORGANON_HOST_BIN = join(tempHome, "missing-host");
		process.env.ORGANON_CLI_CHANNEL = "desktop-bundled";
		try {
			await expect(
				spawnHost({
					organizationId: "00000000-0000-0000-0000-000000000001",
					sessionToken: "session-token",
					api: createApi(),
					port: 54879,
					daemon: true,
				}),
			).rejects.toThrow(/bundled with the Organon desktop app/);
		} finally {
			process.env.ORGANON_HOST_BIN = hostBin;
			delete process.env.ORGANON_CLI_CHANNEL;
		}
	});

	test("stops the host when the manifest cannot be written", async () => {
		const organizationId = "00000000-0000-0000-0000-000000000002";
		const manifestDir = dirname(hostServiceLogPath(organizationId));
		mkdirSync(dirname(manifestDir), { recursive: true });
		writeFileSync(manifestDir, "");
		globalThis.fetch = mock(
			async () => new Response("ok", { status: 200 }),
		) as unknown as typeof fetch;

		await expect(
			spawnHost({
				organizationId,
				sessionToken: "session-token",
				api: createApi(),
				port: 54879,
				daemon: false,
			}),
		).rejects.toThrow();

		const child = spawnMock.mock.results[0]?.value as {
			kill: ReturnType<typeof mock>;
		};
		expect(child.kill).toHaveBeenCalledWith("SIGTERM");
	});

	test("passes ORGANON_AUTH_CONFIG_PATH when provided", async () => {
		globalThis.fetch = mock(
			async () => new Response("ok", { status: 200 }),
		) as unknown as typeof fetch;

		await spawnHost({
			organizationId: "00000000-0000-0000-0000-000000000001",
			sessionToken: "session-token",
			authConfigPath: getOrganonConfigPath(),
			api: createApi(),
			port: 54879,
			daemon: true,
		});

		expect(spawnCalls[0]?.options.env?.ORGANON_HOST_AUTO_UPDATE).toBe("false");
		expect(spawnMock).toHaveBeenCalledTimes(1);
		expect(spawnCalls[0]?.options.env?.ORGANON_AUTH_CONFIG_PATH).toBe(
			getOrganonConfigPath(),
		);
		expect(spawnCalls[0]?.options.env?.AUTH_TOKEN).toBe("session-token");
	});

	test("reports the host process exit so the caller can stop supervising nothing", async () => {
		globalThis.fetch = mock(
			async () => new Response("ok", { status: 200 }),
		) as unknown as typeof fetch;

		const { exited } = await spawnHost({
			organizationId: "00000000-0000-0000-0000-000000000001",
			sessionToken: "session-token",
			api: createApi(),
			port: 54879,
			daemon: false,
		});

		let settled = false;
		void exited.then(() => {
			settled = true;
		});
		await Promise.resolve();
		expect(settled).toBe(false);

		for (const listener of exitListeners) listener(null, "SIGSEGV");
		const exit = await exited;
		expect(exit).toEqual({ code: null, signal: "SIGSEGV" });
		expect(describeHostExit(exit)).toBe("killed by SIGSEGV");
		expect(describeHostExit({ code: 3, signal: null })).toBe("exit code 3");
	});
});

test("runs the Rust host with the environment the desktop gives it (R6)", async () => {
	globalThis.fetch = mock(
		async () => new Response("ok"),
	) as unknown as typeof fetch;
	await spawnHost({
		organizationId: "00000000-0000-0000-0000-000000000001",
		sessionToken: "session-token",
		api: createApi(),
		port: 54879,
		daemon: true,
	});
	const call = spawnCalls[0];
	expect(call?.command).toBe(hostBin);
	expect(call?.args).toEqual(["serve"]);
	const env = call?.options.env ?? {};
	// The dist layout around the CLI binary: <bundle>/bin/organon.
	const bundle = dirname(dirname(process.execPath));
	expect(env.ORGANON_NEXT_HOST_PORT).toBe("54879");
	expect(env.HOST_SERVICE_SECRET).toMatch(/^[0-9a-f]{64}$/);
	expect(env.ORGANON_NEXT_NODE).toBe(join(bundle, "lib", "node"));
	expect(env.ORGANON_NEXT_NODE_MODULES).toBe(
		join(bundle, "lib", "node_modules"),
	);
	expect(env.ORGANON_PTY_DAEMON_SCRIPT_PATH).toBe(
		join(bundle, "lib", "pty-daemon.js"),
	);
	expect(env.HOST_MIGRATIONS_FOLDER).toBe(join(bundle, "share", "migrations"));
	expect(env.ORGANON_CHAT_V3_MIGRATIONS).toBe(
		join(bundle, "lib", "chat-migrations"),
	);
	expect(env.HOST_DB_PATH).toContain("00000000-0000-0000-0000-000000000001");
});

test("passes the auto-update opt-in to the host", async () => {
	globalThis.fetch = mock(
		async () => new Response("ok"),
	) as unknown as typeof fetch;
	await spawnHost({
		organizationId: "00000000-0000-0000-0000-000000000001",
		sessionToken: "session-token",
		api: createApi(),
		port: 54879,
		daemon: true,
		autoUpdate: true,
	});
	expect(spawnCalls[0]?.options.env?.ORGANON_HOST_AUTO_UPDATE).toBe("true");
});
