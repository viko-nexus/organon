import { NINE_ROUTER_ARGS } from "shared/nine-router";

export interface NineRouterStatus {
	installed: boolean;
	running: boolean;
	/** True when this Organon started it, and so stops it on quit. */
	startedByOrganon: boolean;
}

type Started = { kill: () => void };

/** Starts the owner's 9Router with Organon, and stops only the one it started. */
export function createNineRouterService(deps: {
	autoStart: () => boolean;
	resolveBinary: () => Promise<string | null>;
	isRunning: () => Promise<boolean>;
	spawn: (binary: string, args: string[]) => Started;
}) {
	let started: Started | null = null;

	return {
		async ensureStarted(): Promise<void> {
			if (started || !deps.autoStart()) return;
			const binary = await deps.resolveBinary();
			if (!binary || (await deps.isRunning())) return;
			started = deps.spawn(binary, NINE_ROUTER_ARGS);
		},
		async status(): Promise<NineRouterStatus> {
			const [binary, running] = await Promise.all([
				deps.resolveBinary(),
				deps.isRunning(),
			]);
			return {
				installed: binary !== null,
				running,
				startedByOrganon: started !== null,
			};
		},
		stop(): void {
			started?.kill();
			started = null;
		},
	};
}

export type NineRouterService = ReturnType<typeof createNineRouterService>;
