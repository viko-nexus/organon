import { useEffect, useRef } from "react";
import { useAgentProfiles } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import { V2_USER_PREFERENCES_ID } from "renderer/routes/_authenticated/providers/CollectionsProvider/dashboardSidebarLocal/schema";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import {
	DEFAULT_AGENT_ID,
	defaultBackups,
} from "renderer/routes/_authenticated/utils/agentBackupOrder";

/**
 * Gives the default agent the saved provider list once (D-91), so the host can move a chat along
 * it with no window open. Backups the default agent already has stay.
 */
export function useSeedDefaultBackups(): void {
	const { activeHostUrl } = useLocalHostService();
	const collections = useCollections();
	const { list, seedDefault } = useAgentProfiles(activeHostUrl);
	const missing =
		list.data !== undefined &&
		!list.data.broken.includes(DEFAULT_AGENT_ID) &&
		!list.data.agents.find((agent) => agent.id === DEFAULT_AGENT_ID)
			?.backupModels;
	const asked = useRef(false);
	useEffect(() => {
		if (!missing || asked.current) return;
		asked.current = true;
		void collections.v2UserPreferences.stateWhenReady().then((rows) => {
			seedDefault(
				defaultBackups(rows.get(V2_USER_PREFERENCES_ID)?.chatProviderFallback),
			);
		});
	}, [missing, collections, seedDefault]);
}
