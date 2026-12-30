import { describe, expect, it } from "bun:test";
import {
	authRespawnOn,
	frontDoorEnv,
	hostOnlyEnv,
	hostOnlyOn,
	nextTerminalsEnv,
	resolveFrontDoor,
} from "./next-front-door";

const binary = "/App/Contents/Resources/resources/bin/organon-next-host";

function resolve(files: string[], isPackaged = true, devBinary = "") {
	return resolveFrontDoor({
		isPackaged,
		resourcesPath: "/App/Contents/Resources",
		homeDir: "/home/.organon",
		exists: (file) => files.includes(file),
		devBinary,
	});
}

describe("resolveFrontDoor", () => {
	it("starts a dev build of the front door only in a dev app", () => {
		expect(resolve([binary], false, "/dev/host")).toBe("/dev/host");
		expect(resolve([binary], true, "/dev/host")).toBe(binary);
	});

	it("starts the shipped binary in a packaged build", () => {
		expect(resolve([binary])).toBe(binary);
	});

	it("runs host-service alone without the binary, in dev, or when turned off", () => {
		expect(resolve([])).toBeNull();
		expect(resolve([binary], false)).toBeNull();
		expect(resolve([binary, "/home/.organon/next-front-door-off"])).toBeNull();
	});
});

describe("frontDoorEnv", () => {
	it("keeps host-service's environment and points the front door at it", () => {
		const env = frontDoorEnv(
			{
				ELECTRON_RUN_AS_NODE: "1",
				HOME: "/Users/me",
				TMPDIR: "/var/folders/x/T/",
				HOST_SERVICE_PORT: "5001",
				HOST_SERVICE_SECRET: "s",
			},
			{
				publicPort: 5000,
				hostPort: 5001,
				nodePath: "/App/Contents/MacOS/Organon",
				appPath: "/App/Contents/Resources/app.asar",
			},
		);
		expect(env).toEqual({
			HOME: "/Users/me",
			TMPDIR: "/var/folders/x/T/",
			HOST_SERVICE_PORT: "5001",
			HOST_SERVICE_SECRET: "s",
			ORGANON_NEXT_HOST_PORT: "5000",
			ORGANON_NEXT_UPSTREAM: "http://127.0.0.1:5001",
			ORGANON_NEXT_NODE: "/App/Contents/MacOS/Organon",
			ORGANON_NEXT_NODE_MODULES:
				"/App/Contents/Resources/app.asar/node_modules",
		});
	});
});

describe("nextTerminalsEnv", () => {
	const base = {
		homeDir: "/home/.organon",
		hostScript: "/app.asar/dist/main/host-service.js",
		exists: () => false,
	};

	it("hands the terminals to the front door, with the daemon next to host-service", () => {
		expect(nextTerminalsEnv({ ...base, frontDoor: true })).toEqual({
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
			ORGANON_PTY_DAEMON_SCRIPT_PATH: "/app.asar/dist/main/pty-daemon.js",
		});
	});

	it("keeps them on host-service without the front door or with the off file", () => {
		expect(nextTerminalsEnv({ ...base, frontDoor: false })).toEqual({});
		expect(
			nextTerminalsEnv({
				...base,
				frontDoor: true,
				exists: (file) => file === "/home/.organon/next-terminals-off",
			}),
		).toEqual({});
	});
});

describe("authRespawnOn", () => {
	const homeDir = "/home/.organon";
	const off = (file: string) => file === "/home/.organon/next-terminals-off";

	it("reuses the last token on a respawn unless the off file is there", () => {
		expect(authRespawnOn({ homeDir, exists: () => false, env: {} })).toBe(true);
		expect(authRespawnOn({ homeDir, exists: off, env: {} })).toBe(false);
		expect(
			authRespawnOn({
				homeDir,
				exists: off,
				env: { ORGANON_NEXT_AUTH_RESPAWN: "1" },
			}),
		).toBe(true);
	});
});

describe("hostOnlyOn and hostOnlyEnv (7-8c-4)", () => {
	it("runs the Rust host alone only with the file in the app home", () => {
		const exists = (files: string[]) => (file: string) => files.includes(file);
		const homeDir = "/home/.organon";
		expect(hostOnlyOn({ homeDir, exists: exists([]) })).toBe(false);
		expect(
			hostOnlyOn({
				homeDir,
				exists: exists(["/home/.organon/next-host-only"]),
			}),
		).toBe(true);
	});

	it("gives no upstream and the three host-only flags", () => {
		const env = hostOnlyEnv(
			{ ELECTRON_RUN_AS_NODE: "1", HOME: "/Users/me" },
			{ publicPort: 4890, nodePath: "/App/node", appPath: "/App/app.asar" },
		);
		expect(env.ORGANON_NEXT_UPSTREAM).toBeUndefined();
		expect(env.ELECTRON_RUN_AS_NODE).toBeUndefined();
		expect(env).toMatchObject({
			HOME: "/Users/me",
			ORGANON_NEXT_HOST_PORT: "4890",
			ORGANON_NEXT_HOST_ONLY: "1",
			ORGANON_NEXT_HOST_MANIFEST: "1",
			ORGANON_NEXT_SELF_START: "1",
		});
		const terminals = nextTerminalsEnv({
			frontDoor: true,
			homeDir: "/home/.organon",
			hostScript: "/App/host-service.js",
			exists: () => false,
		});
		for (const flag of [
			"ORGANON_NEXT_HOST_ONLY",
			"ORGANON_NEXT_HOST_MANIFEST",
			"ORGANON_NEXT_SELF_START",
		]) {
			expect(terminals[flag]).toBeUndefined();
		}
	});
});
