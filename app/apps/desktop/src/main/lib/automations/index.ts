import { powerMonitor } from "electron";
import {
	getHostServiceCoordinator,
	type HostServiceStatusEvent,
} from "main/lib/host-service-coordinator";
import type { LocalIdentity } from "../local-api/identity";
import type { LocalProcedure } from "../local-api/procedures";
import { guardAutomations } from "../resource-guard";
import {
	createHostForwarding,
	createRunsChangedProcedure,
	createSchedulerRelay,
} from "./forward";
import { createLocalHostCaller, type HostCaller } from "./host-caller";

function hostFor(identity: LocalIdentity): () => HostCaller | null {
	return () => {
		const connection = getHostServiceCoordinator().getConnection(
			identity.organizationId,
		);
		return connection ? createLocalHostCaller(connection) : null;
	};
}

/**
 * Automations live in this machine's host since phase 29 (D-134): the local
 * API forwards their procedures there, and the host reports run changes back
 * through `realtime.automationRunsChanged`.
 */
export function createLocalAutomations(
	identity: LocalIdentity,
	onRunsChanged: () => void,
): Record<string, LocalProcedure> {
	return {
		...createHostForwarding(hostFor(identity)),
		...createRunsChangedProcedure(onRunsChanged),
	};
}

/** Sends wake and unlock, and the resource guard's hold, to the host's scheduler. */
export function relayAutomationSignals(identity: LocalIdentity): void {
	const relay = createSchedulerRelay(hostFor(identity));
	powerMonitor.on("resume", relay.wake);
	powerMonitor.on("unlock-screen", relay.wake);
	getHostServiceCoordinator().on(
		"status-changed",
		(event: HostServiceStatusEvent) => {
			if (
				event.organizationId === identity.organizationId &&
				event.status === "running"
			) {
				relay.connected();
			}
		},
	);
	guardAutomations(relay);
}
