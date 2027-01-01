import { getHostServiceCoordinator } from "main/lib/host-service-coordinator";
import type { LocalIdentity } from "../local-api/identity";
import type { LocalProcedure } from "../local-api/procedures";
import { createHostForwarding } from "./forward";
import { createLocalHostCaller } from "./host-caller";

/**
 * Automations live in this machine's host since phase 29 (D-134): the local
 * API forwards their procedures there.
 */
export function createLocalAutomations(
	identity: LocalIdentity,
): Record<string, LocalProcedure> {
	return createHostForwarding(() => {
		const connection = getHostServiceCoordinator().getConnection(
			identity.organizationId,
		);
		return connection ? createLocalHostCaller(connection) : null;
	});
}
