export type PressureLevel = "normal" | "warn" | "critical";

export interface GuardProcess {
	pid: number;
	name: string;
	memoryMb: number;
	/** Runs under an Organon host service or terminal, so the guard may pause it. */
	agent: boolean;
}

export interface GuardReading {
	at: number;
	level: PressureLevel;
	/** Heaviest first; empty while memory is normal. */
	processes: GuardProcess[];
}

export interface PausedProcess extends GuardProcess {
	pausedAt: number;
}

export interface GuardState {
	level: PressureLevel;
	levelSince: number;
	paused: PausedProcess[];
	lastPauseAt: number | null;
	/** Processes the owner resumed by hand, with the time. */
	spared: Record<number, number>;
	holding: boolean;
	/** Low memory was reported and has not cleared yet. */
	episode: boolean;
	criticalReported: boolean;
}

export type GuardAction =
	| { kind: "sleep_messages" }
	| { kind: "hold_automations" }
	| { kind: "release_automations" }
	| {
			kind: "pressure";
			level: Exclude<PressureLevel, "normal">;
			heaviest: GuardProcess | null;
	  }
	| { kind: "pause"; process: GuardProcess }
	| { kind: "resume"; pids: number[] }
	| { kind: "recovered"; resumed: number };

export const CRITICAL_PAUSE_AFTER_MS = 20_000;
export const PAUSE_GAP_MS = 30_000;
export const CALM_MS = 30_000;
export const SPARE_MS = 10 * 60_000;
export const MIN_PAUSE_MB = 1_024;

function initialState(at: number): GuardState {
	return {
		level: "normal",
		levelSince: at,
		paused: [],
		lastPauseAt: null,
		spared: {},
		holding: false,
		episode: false,
		criticalReported: false,
	};
}

function heaviestOf(processes: GuardProcess[]): GuardProcess | null {
	return processes.reduce<GuardProcess | null>(
		(top, process) =>
			top === null || process.memoryMb > top.memoryMb ? process : top,
		null,
	);
}

/**
 * One step of the resource guard: what to do for this reading, and the
 * state to compare the next one with.
 */
export function guardStep(
	previous: GuardState | undefined,
	reading: GuardReading,
): { state: GuardState; actions: GuardAction[] } {
	const before = previous ?? initialState(reading.at);
	const actions: GuardAction[] = [];
	const spared = Object.fromEntries(
		Object.entries(before.spared).filter(
			([, at]) => reading.at - at < SPARE_MS,
		),
	);
	const state: GuardState = {
		...before,
		level: reading.level,
		levelSince: reading.level === before.level ? before.levelSince : reading.at,
		spared,
	};

	if (reading.level !== "normal") {
		if (before.level === "normal") actions.push({ kind: "sleep_messages" });
		// Only critical holds automations (D-137): warn is common on a 16 GB Mac.
		if (reading.level === "critical" && !state.holding) {
			actions.push({ kind: "hold_automations" });
			state.holding = true;
		}
		const report =
			!state.episode ||
			(reading.level === "critical" && !state.criticalReported);
		if (report) {
			actions.push({
				kind: "pressure",
				level: reading.level,
				heaviest: heaviestOf(reading.processes),
			});
			state.episode = true;
			state.criticalReported ||= reading.level === "critical";
		}
	}

	if (
		reading.level === "critical" &&
		reading.at - state.levelSince >= CRITICAL_PAUSE_AFTER_MS &&
		(state.lastPauseAt === null ||
			reading.at - state.lastPauseAt >= PAUSE_GAP_MS)
	) {
		const pausedPids = new Set(state.paused.map((process) => process.pid));
		const target = heaviestOf(
			reading.processes.filter(
				(process) =>
					process.agent &&
					process.memoryMb >= MIN_PAUSE_MB &&
					!pausedPids.has(process.pid) &&
					spared[process.pid] === undefined,
			),
		);
		if (target) {
			actions.push({ kind: "pause", process: target });
			state.paused = [...state.paused, { ...target, pausedAt: reading.at }];
			state.lastPauseAt = reading.at;
		}
	}

	// Below critical but not yet normal: the hold ends after the same calm period.
	if (
		state.holding &&
		reading.level === "warn" &&
		before.level === "warn" &&
		reading.at - state.levelSince >= CALM_MS
	) {
		actions.push({ kind: "release_automations" });
		state.holding = false;
	}

	if (
		reading.level === "normal" &&
		before.level === "normal" &&
		reading.at - state.levelSince >= CALM_MS &&
		(state.paused.length > 0 || state.holding)
	) {
		const resumed = state.paused.length;
		if (resumed > 0) {
			actions.push({
				kind: "resume",
				pids: state.paused.map((process) => process.pid),
			});
		}
		if (state.holding) actions.push({ kind: "release_automations" });
		actions.push({ kind: "recovered", resumed });
		state.paused = [];
		state.lastPauseAt = null;
		state.holding = false;
		state.episode = false;
		state.criticalReported = false;
	}

	return { state, actions };
}

/** The owner resumed `pid` by hand: drop it from the paused list and leave it be. */
export function spareProcess(
	state: GuardState,
	pid: number,
	at: number,
): GuardState {
	return {
		...state,
		paused: state.paused.filter((process) => process.pid !== pid),
		spared: { ...state.spared, [pid]: at },
	};
}

/** `pid` ended or was stopped: drop it from the paused list. */
export function forgetProcess(state: GuardState, pid: number): GuardState {
	return {
		...state,
		paused: state.paused.filter((process) => process.pid !== pid),
	};
}
