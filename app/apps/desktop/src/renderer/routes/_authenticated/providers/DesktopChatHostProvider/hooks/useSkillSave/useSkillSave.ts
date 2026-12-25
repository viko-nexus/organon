import { useMemo } from "react";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

/** Saves a skill a chat notice offers, through the host of `workspaceId`. */
export function useSkillSave(workspaceId: string | null) {
	const hostUrl = useWorkspaceHostUrl(workspaceId);
	return useMemo(
		() =>
			hostUrl
				? (sessionId: string, itemId: string) =>
						getHostServiceClientByUrl(hostUrl).skillLearning.save.mutate({
							sessionId,
							itemId,
						})
				: null,
		[hostUrl],
	);
}
