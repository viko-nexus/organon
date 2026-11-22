import { execFile } from "node:child_process";
import { EventEmitter } from "node:events";
import { readFileSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { app, Notification } from "electron";
import { ORGANON_HOME_DIR } from "main/lib/app-environment";
import { appState } from "main/lib/app-state";
import { messagesEvents } from "main/lib/messages";
import type {
	GuardAction,
	GuardProcess,
	PressureLevel,
} from "shared/resource-guard/policy";
import {
	captureProcessSnapshot,
	enrichWithPhysFootprint,
} from "../resource-metrics/process-tree";
import {
	readMemoryPressure,
	readRoots,
} from "../resource-metrics/resource-journal";
import { agentPids, classifyProcesses } from "./guard-processes";
import {
	createResourceGuard,
	type GuardSignal,
	type PausedRecord,
	type ResourceGuardView,
} from "./resource-guard";

const execFileAsync = promisify(execFile);

const CHECK_INTERVAL_MS = 5_000;
const FOOTPRINT_CANDIDATES = 30;

export type { ResourceGuardView } from "./resource-guard";

export const resourceGuardEvents = new EventEmitter();

interface Holdable {
	hold(): void;
	release(): void;
}

let automations: Holdable | null = null;
let automationsHeld = false;

/** The automation scheduler the guard holds while memory is short. */
export function guardAutomations(scheduler: Holdable): void {
	automations = scheduler;
	if (automationsHeld) scheduler.hold();
}

function holdAutomations(): void {
	automationsHeld = true;
	automations?.hold();
}

function releaseAutomations(): void {
	automationsHeld = false;
	automations?.release();
}

const LEVELS = new Set<PressureLevel>(["normal", "warn", "critical"]);

/** Dev builds only: simulating real pressure (`memory_pressure -S`) needs root. */
async function readTestLevel(): Promise<PressureLevel | null> {
	if (app.isPackaged) return null;
	const text = await readFile(
		join(ORGANON_HOME_DIR, "resource-guard-test-level"),
		"utf8",
	).catch(() => "");
	const level = text.trim() as PressureLevel;
	return LEVELS.has(level) ? level : null;
}

async function readLevel(): Promise<PressureLevel | null> {
	const forced = await readTestLevel();
	if (forced) return forced;
	if (process.platform !== "darwin") return null;
	return (await readMemoryPressure()).level ?? null;
}

async function readProcesses(): Promise<GuardProcess[]> {
	const snapshot = await captureProcessSnapshot();
	const found = await readRoots();
	const roots = {
		desktopPid: process.pid,
		hostServicePids: found.hostServicePids.map(({ pid }) => pid),
		ptyDaemonPids: found.ptyDaemonPids.map(({ pid }) => pid),
	};
	// Under pressure macOS compresses memory, so RSS alone can miss a big process.
	const heaviest = [...snapshot.byPid.values()]
		.sort((a, b) => b.memory - a.memory)
		.slice(0, FOOTPRINT_CANDIDATES)
		.map((info) => info.pid);
	enrichWithPhysFootprint(snapshot, [
		...new Set([...heaviest, ...agentPids(snapshot, roots)]),
	]);
	return classifyProcesses(snapshot, roots);
}

function signal(pid: number, name: GuardSignal): void {
	try {
		process.kill(pid, name);
	} catch {
		// The process ended on its own.
	}
}

async function identify(pid: number): Promise<string | null> {
	const { stdout } = await execFileAsync(
		"ps",
		["-o", "lstart=,comm=", "-p", String(pid)],
		{
			timeout: 5_000,
		},
	).catch(() => ({ stdout: "" }));
	return stdout.trim() || null;
}

const PAUSED_PATH = join(ORGANON_HOME_DIR, "resource-guard-paused.json");

function loadPaused(): PausedRecord[] {
	try {
		const records: unknown = JSON.parse(readFileSync(PAUSED_PATH, "utf8"));
		return Array.isArray(records)
			? records.filter(
					(record): record is PausedRecord =>
						Number.isInteger(record?.pid) &&
						record.pid > 0 &&
						typeof record?.identity === "string",
				)
			: [];
	} catch {
		return [];
	}
}

function savePaused(records: PausedRecord[]): void {
	try {
		writeFileSync(PAUSED_PATH, JSON.stringify(records), { mode: 0o600 });
	} catch (error) {
		console.warn("[resource-guard] could not save paused processes:", error);
	}
}

function gb(memoryMb: number): string {
	return (memoryMb / 1024).toFixed(1);
}

function notificationText(action: GuardAction): string | null {
	switch (action.kind) {
		case "pressure": {
			const name = action.heaviest?.name ?? "";
			const size = action.heaviest ? gb(action.heaviest.memoryMb) : "";
			if (action.level === "critical") {
				return action.heaviest
					? i18n._(
							msg({
								message: `Memory is critically low. Heaviest: ${name} (${size} GB).`,
							}),
						)
					: i18n._(msg({ message: "Memory is critically low." }));
			}
			return action.heaviest
				? i18n._(
						msg({
							message: `Memory is running low. Messages went to sleep and automations wait. Heaviest: ${name} (${size} GB).`,
						}),
					)
				: i18n._(
						msg({
							message:
								"Memory is running low. Messages went to sleep and automations wait.",
						}),
					);
		}
		case "pause": {
			const { name } = action.process;
			const size = gb(action.process.memoryMb);
			return i18n._(
				msg({
					message: `Paused ${name} (${size} GB) so the Mac stays usable. It resumes when memory is free.`,
				}),
			);
		}
		case "recovered":
			return action.resumed > 0
				? i18n._(
						msg({
							message: "Memory is back to normal. Paused processes resumed.",
						}),
					)
				: i18n._(msg({ message: "Memory is back to normal." }));
		default:
			return null;
	}
}

function notify(action: GuardAction): void {
	const body = notificationText(action);
	if (!body || !Notification.isSupported()) return;
	new Notification({
		title: i18n._(msg({ message: "Resource guard" })),
		body,
	}).show();
}

export const resourceGuard = createResourceGuard({
	enabled: () => appState.data.resourceGuardState.enabled,
	readLevel,
	readProcesses,
	identify,
	signal,
	loadPaused,
	savePaused,
	sleepMessages: () => messagesEvents.emit("event", { type: "pressure" }),
	holdAutomations,
	releaseAutomations,
	notify,
	onState: (view: ResourceGuardView) => resourceGuardEvents.emit("state", view),
});

export function initResourceGuard(): void {
	void resourceGuard
		.recover()
		.catch((error: unknown) => {
			console.warn("[resource-guard] could not resume earlier pauses:", error);
		})
		.then(() => resourceGuard.start(CHECK_INTERVAL_MS));
	app.on("will-quit", () => {
		void resourceGuard.stop();
	});
}
