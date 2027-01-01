import { TRPCError } from "@trpc/server";
import type { LocalProcedure } from "../local-api/procedures";
import { HostCallError, type HostCaller } from "./host-caller";

/** The procedures this machine's host answers for the local API (phase 29, D-134). */
const QUERIES = [
	"automation.list",
	"automation.get",
	"automation.getPrompt",
	"automation.listRuns",
	"automation.listOrgRuns",
	"automation.latestRuns",
	"automation.orgRunStats",
	"automation.runPayload",
	"automation.versions.list",
	"automation.versions.getContent",
	"host.list",
] as const;

const MUTATIONS = [
	"automation.create",
	"automation.update",
	"automation.setPrompt",
	"automation.setGroup",
	"automation.setEnabled",
	"automation.delete",
	"automation.archive",
	"automation.unarchive",
	"automation.deleteArchived",
	"automation.runNow",
	"automation.validateRrule",
	"automation.versions.restore",
] as const;

function rethrow(error: unknown): never {
	if (error instanceof HostCallError) {
		throw new TRPCError({
			code: (error.code ?? "INTERNAL_SERVER_ERROR") as TRPCError["code"],
			message: error.message,
			...(error.automationErrorCode && {
				cause: { automationErrorCode: error.automationErrorCode },
			}),
		});
	}
	throw error;
}

/**
 * The `automation.*` procedures and `host.list`, answered by this machine's
 * host: the renderer and the CLI call the local API as before.
 */
export function createHostForwarding(
	host: () => HostCaller | null,
): Record<string, LocalProcedure> {
	const forward =
		(
			procedure: string,
			type: "query" | "mutation",
		): LocalProcedure["resolve"] =>
		async (input) => {
			const caller = host();
			if (!caller) {
				throw new TRPCError({
					code: "SERVICE_UNAVAILABLE",
					message: "The host service is not running",
				});
			}
			return caller[type](procedure, input).catch(rethrow);
		};
	return Object.fromEntries([
		...QUERIES.map((path) => [
			path,
			{ type: "query", resolve: forward(path, "query") },
		]),
		...MUTATIONS.map((path) => [
			path,
			{ type: "mutation", resolve: forward(path, "mutation") },
		]),
	]);
}

/** The host calls this after it records or settles a run, so open windows refetch. */
export function createRunsChangedProcedure(
	onRunsChanged: () => void,
): Record<string, LocalProcedure> {
	return {
		"realtime.automationRunsChanged": {
			type: "mutation",
			resolve: () => {
				onRunsChanged();
				return null;
			},
		},
	};
}

/**
 * The host scheduler's hold and wake. A host that restarts has no hold, so the
 * guard's current state goes again with each wake and when the host comes up.
 * A failed send is logged: the next tick still runs.
 */
export function createSchedulerRelay(host: () => HostCaller | null) {
	let held = false;
	const send = (procedure: string, input: unknown) => {
		const caller = host();
		if (!caller) return;
		caller.mutation(procedure, input).catch((error) => {
			console.warn(`[automations] ${procedure} failed:`, error);
		});
	};
	const sendHold = () => send("automationScheduler.setHeld", { held });
	return {
		wake: () => {
			sendHold();
			send("automationScheduler.wake", {});
		},
		hold: () => {
			held = true;
			sendHold();
		},
		release: () => {
			held = false;
			sendHold();
		},
		connected: sendHold,
	};
}
