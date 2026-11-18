import { type RemoteAccessProvider, settings } from "@organon/local-db";
import { powerMonitor, powerSaveBlocker } from "electron";
import { localDb } from "main/lib/local-db";
import { createKeepAwake, type KeepAwake } from "./keep-awake";

export const DEFAULT_REMOTE_ACCESS_PROVIDER: RemoteAccessProvider =
	"cloudflare-mesh";

function settingsRow() {
	return (
		localDb.select().from(settings).get() ??
		localDb.insert(settings).values({ id: 1 }).returning().get()
	);
}

export function readRemoteAccessSettings(): {
	provider: RemoteAccessProvider;
	keepAwakeOnPower: boolean;
} {
	const row = settingsRow();
	return {
		provider: row.remoteAccessProvider ?? DEFAULT_REMOTE_ACCESS_PROVIDER,
		keepAwakeOnPower: row.keepAwakeOnPower ?? false,
	};
}

export function writeRemoteAccessSettings(
	patch: Partial<{
		remoteAccessProvider: RemoteAccessProvider;
		keepAwakeOnPower: boolean;
	}>,
): void {
	// Target the row settingsRow() reads: legacy databases can hold a non-1 id.
	const { id } = settingsRow();
	localDb
		.insert(settings)
		.values({ id, ...patch })
		.onConflictDoUpdate({ target: settings.id, set: patch })
		.run();
}

let keepAwake: KeepAwake | null = null;

/** Applies the keep-awake setting from launch on; call once the app is ready. */
export function getKeepAwake(): KeepAwake {
	keepAwake ??= createKeepAwake({
		power: powerMonitor,
		blocker: powerSaveBlocker,
		enabled: () => readRemoteAccessSettings().keepAwakeOnPower,
	});
	return keepAwake;
}

export {
	CLOUDFLARE_MESH_RANGE,
	readRemoteAccessStatus,
	TAILSCALE_RANGE,
} from "./remote-access-status";
