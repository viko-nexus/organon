import {
	automationPromptVersions,
	automationRuns,
	automations,
	automationTriggers,
} from "@organon/local-db";
import { localDb } from "main/lib/local-db";
import type { LocalIdentity } from "../local-api/identity";
import type { LocalProcedure } from "../local-api/procedures";
import { createAutomationProcedures } from "./automation-procedures";
import {
	type AutomationStore,
	createAutomationStore,
} from "./automation-store";

/** Local automations for the signed-in local user: the store and its API procedures. */
export function createLocalAutomations(identity: LocalIdentity): {
	store: AutomationStore;
	procedures: Record<string, LocalProcedure>;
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
	});
	return {
		store,
		procedures: createAutomationProcedures(store, {
			userName: () => identity.userName,
		}),
	};
}
