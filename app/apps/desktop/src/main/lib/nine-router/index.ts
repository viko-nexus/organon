import { spawn } from "node:child_process";
import { accessSync, constants, mkdirSync, openSync } from "node:fs";
import { delimiter, join } from "node:path";
import { app, safeStorage } from "electron";
import { getShellEnvironment } from "lib/trpc/routers/utils/shell-env";
import { NINE_ROUTER_URL } from "shared/nine-router";
import { appState } from "../app-state";
import { createMailSecrets } from "../mail/mail-secrets";
import { createNineRouterService } from "./nine-router-service";
import {
	nineRouterSessionCookie,
	signInToNineRouter,
} from "./nine-router-signin";
import { createNineRouterUsageReader } from "./nine-router-usage";

export type {
	NineRouterAccountUsage,
	NineRouterUsageResult,
} from "./nine-router-usage";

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

/**
 * 9Router dashboard passwords, encrypted with the OS keychain key and kept
 * per server address, so a password is only ever sent to the server it was
 * saved for.
 */
export const nineRouterPasswords = createMailSecrets({
	file: () => join(app.getPath("userData"), "nine-router-secrets.json"),
	encrypt: (plain) => safeStorage.encryptString(plain),
	decrypt: (data) => safeStorage.decryptString(data),
});

export { signInToNineRouter, signOutOfNineRouter } from "./nine-router-signin";

/** A quiet SSO renewal gets this long before the owner is asked to sign in. */
const QUIET_RENEWAL_MS = 20_000;

export const nineRouterUsage = createNineRouterUsageReader({
	fetch: (url, init) => fetch(url, init),
	password: (serverUrl) => nineRouterPasswords.get(serverUrl),
	sessionCookie: nineRouterSessionCookie,
	renewSession: async (serverUrl) => {
		if (!appState.data.nineRouterState.ssoServerUrls.includes(serverUrl)) {
			return "unavailable";
		}
		const renewed = await signInToNineRouter(serverUrl, {
			visible: false,
			timeoutMs: QUIET_RENEWAL_MS,
		});
		return renewed ? "renewed" : "failed";
	},
});
