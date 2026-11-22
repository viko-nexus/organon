import type { Server } from "node:http";
import { nativeImage } from "electron";
import {
	loadToken,
	saveOrganizationIds,
	saveToken,
} from "lib/trpc/routers/auth/utils/auth-functions";
import { createLocalAutomations } from "../automations";
import { guardAutomations } from "../resource-guard";
import { loadOrCreateLocalIdentity, saveLocalIdentity } from "./identity";
import { attachNudgeSocket } from "./nudges";
import { createProfileProcedures } from "./profile";
import { startLocalApiServer } from "./server";
import { createAvatarShrinker } from "./shrink-avatar";

const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "[::1]"]);
const SESSION_DAYS = 3650;

export { loadOrCreateLocalIdentity } from "./identity";

/**
 * Signs this machine in as the local user and serves the API the app expects
 * at `apiUrl`, so Organon opens with no sign-in screen and no cloud. Does
 * nothing when `apiUrl` is not a loopback address.
 */
export async function startLocalApi({
	homeDir,
	apiUrl,
}: {
	homeDir: string;
	apiUrl: string;
}): Promise<Server | null> {
	const url = new URL(apiUrl);
	if (!LOOPBACK_HOSTS.has(url.hostname)) {
		console.warn(`[local-api] API URL ${apiUrl} is not local; not serving it`);
		return null;
	}
	const identity = loadOrCreateLocalIdentity(homeDir);

	const stored = await loadToken();
	const expired =
		!stored.expiresAt || Date.parse(stored.expiresAt) <= Date.now();
	if (stored.token !== identity.token || expired) {
		await saveToken({
			token: identity.token,
			expiresAt: new Date(
				Date.now() + SESSION_DAYS * 24 * 60 * 60 * 1000,
			).toISOString(),
		});
	}
	const current = await loadToken();
	const ids = current.organizationIds ?? [];
	if (ids.length !== 1 || ids[0] !== identity.organizationId) {
		await saveOrganizationIds({
			token: identity.token,
			organizationIds: [identity.organizationId],
			expectedRevision: current.organizationIdsRevision,
		});
	}

	try {
		let nudge: ReturnType<typeof attachNudgeSocket>["nudge"] = () => {};
		const automations = createLocalAutomations(identity, {
			onRunsChanged: () => nudge(["automation_runs"]),
		});
		const persist = () => saveLocalIdentity(homeDir, identity);
		const server = await startLocalApiServer(identity, apiUrl, persist, {
			...automations.procedures,
			...createProfileProcedures(
				identity,
				persist,
				createAvatarShrinker((image) => nativeImage.createFromBuffer(image)),
			),
		});
		nudge = attachNudgeSocket(server, identity).nudge;
		console.log(`[local-api] serving ${url.origin}`);
		automations.scheduler.start();
		guardAutomations(automations.scheduler);
		return server;
	} catch (error) {
		console.error(`[local-api] could not listen on ${url.origin}:`, error);
		return null;
	}
}
