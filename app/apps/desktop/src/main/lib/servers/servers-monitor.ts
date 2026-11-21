import {
	type ServerAlert,
	type ServerReadResult,
	type ServerSnapshot,
	type ServersSettings,
	serverAlerts,
} from "shared/servers";

/** Background readings are this far apart; the Servers page reads more often. */
export const MONITOR_INTERVAL_MS = 5 * 60_000;
/** The first background reading waits for the app to settle. */
const FIRST_DELAY_MS = 60_000;

/**
 * Reads the shown servers in the background while Servers and its alerts are
 * on, and reports each reading and each change worth an alert.
 */
export function createServersMonitor(deps: {
	settings: () => ServersSettings;
	listAliases: () => Promise<string[]>;
	read: (alias: string) => Promise<ServerReadResult>;
	onReading: (alias: string, result: ServerReadResult) => void;
	onAlerts: (alias: string, alerts: ServerAlert[]) => void;
}) {
	const snapshots = new Map<string, ServerSnapshot>();
	let timer: ReturnType<typeof setTimeout> | null = null;

	async function tick(): Promise<void> {
		const settings = deps.settings();
		if (!settings.enabled || !settings.alerts) return;
		const aliases = (await deps.listAliases()).filter(
			(alias) => !settings.hidden.includes(alias),
		);
		for (const alias of snapshots.keys()) {
			if (!aliases.includes(alias)) snapshots.delete(alias);
		}
		await Promise.all(
			aliases.map(async (alias) => {
				const result = await deps.read(alias);
				deps.onReading(alias, result);
				const next = serverAlerts(snapshots.get(alias), result);
				snapshots.set(alias, next.snapshot);
				if (next.alerts.length > 0) deps.onAlerts(alias, next.alerts);
			}),
		);
	}

	function schedule(delayMs: number) {
		timer = setTimeout(() => {
			void tick()
				.catch((error) =>
					console.warn("[servers] Background reading failed", error),
				)
				.finally(() => {
					if (timer) schedule(MONITOR_INTERVAL_MS);
				});
		}, delayMs);
	}

	function stop() {
		if (timer) clearTimeout(timer);
		timer = null;
		snapshots.clear();
	}

	return {
		tick,
		stop,
		/** Starts or stops to match the settings. */
		sync() {
			const settings = deps.settings();
			const wanted = settings.enabled && settings.alerts;
			if (wanted && !timer) schedule(FIRST_DELAY_MS);
			if (!wanted && timer) stop();
		},
	};
}
