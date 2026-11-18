import {
	automationPromptVersions,
	automationRuns,
	automations,
	automationTriggers,
} from "@organon/local-db";
import { powerMonitor } from "electron";
import { getHostServiceCoordinator } from "main/lib/host-service-coordinator";
import { localDb } from "main/lib/local-db";
import type { LocalIdentity } from "../local-api/identity";
import type { LocalProcedure } from "../local-api/procedures";
import { createAutomationProcedures } from "./automation-procedures";
import {
	type AutomationStore,
	createAutomationStore,
} from "./automation-store";
import { createAutomationDispatcher } from "./dispatcher";
import { createLocalHostCaller, type HostCaller } from "./host-caller";
import {
	type AutomationScheduler,
	createAutomationScheduler,
} from "./scheduler";

const HOST_WAIT_MS = 60_000;
const HOST_POLL_MS = 1_000;

/** The host service starts after the app; a run due at launch waits for it. */
async function waitForHost(organizationId: string): Promise<HostCaller | null> {
	const deadline = Date.now() + HOST_WAIT_MS;
	for (;;) {
		const connection =
			getHostServiceCoordinator().getConnection(organizationId);
		if (connection) return createLocalHostCaller(connection);
		if (Date.now() >= deadline) return null;
		await new Promise((resolve) => setTimeout(resolve, HOST_POLL_MS));
	}
}

function onWake(listener: () => void): () => void {
	powerMonitor.on("resume", listener);
	powerMonitor.on("unlock-screen", listener);
	return () => {
		powerMonitor.off("resume", listener);
		powerMonitor.off("unlock-screen", listener);
	};
}

/** Local automations for the local user: store, API procedures and scheduler. */
export function createLocalAutomations(
	identity: LocalIdentity,
	{ onRunsChanged }: { onRunsChanged?: () => void } = {},
): {
	store: AutomationStore;
	procedures: Record<string, LocalProcedure>;
	scheduler: AutomationScheduler;
} {
	const store = createAutomationStore({
		db: localDb,
		tables: {
			automations,
			automationTriggers,
			automationRuns,
			automationPromptVersions,
		},
		identity: () => ({
			organizationId: identity.organizationId,
			userId: identity.userId,
		}),
		onRunsChanged,
	});
	const dispatcher = createAutomationDispatcher({
		store,
		host: () => waitForHost(identity.organizationId),
		machineId: () =>
			getHostServiceCoordinator().getConnection(identity.organizationId)
				?.machineId ?? null,
		chatEnabled: () => identity.experimentalChat ?? false,
	});
	return {
		store,
		procedures: createAutomationProcedures(store, {
			userName: () => identity.userName,
			dispatcher,
		}),
		scheduler: createAutomationScheduler({ store, dispatcher, onWake }),
	};
}
