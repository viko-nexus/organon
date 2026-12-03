import { buildHostRoutingKey } from "@organon/shared/host-routing";
import { useMemo } from "react";
import { useRelayUrl } from "renderer/hooks/useRelayUrl";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";

export type WorkspaceHostTarget =
	| { status: "loading" }
	| { status: "not-found" }
	| { status: "local-starting"; hostId: string }
	| {
			status: "ready";
			kind: "local" | "remote";
			hostId: string;
			url: string;
	  }
	// shortcut: nothing resolves to a sandbox since cloud workspaces left (D-80); the sandbox features reading this go in the host sandbox part.
	| {
			status: "ready";
			kind: "sandbox";
			hostId: string;
			url: string;
			desktopUrl: string;
	  };

/**
 * Resolves a workspace ID to its owning host-service target: this machine's
 * host-service, or another host through the relay.
 */
export function useWorkspaceHostTarget(
	workspaceId: string | null,
): WorkspaceHostTarget {
	const { machineId, activeHostUrl } = useLocalHostService();
	const relayUrl = useRelayUrl();
	const { workspaces, isReady } = useHostWorkspaces();

	const match = workspaces.find((w) => w.id === workspaceId) ?? null;

	return useMemo(() => {
		if (!workspaceId) return { status: "loading" };
		if (!match) {
			return isReady ? { status: "not-found" } : { status: "loading" };
		}
		if (machineId && match.hostId === machineId) {
			return activeHostUrl
				? {
						status: "ready",
						kind: "local",
						hostId: match.hostId,
						url: activeHostUrl,
					}
				: { status: "local-starting", hostId: match.hostId };
		}
		const routingKey = buildHostRoutingKey(match.organizationId, match.hostId);
		return {
			status: "ready",
			kind: "remote",
			hostId: match.hostId,
			url: `${relayUrl}/hosts/${routingKey}`,
		};
	}, [workspaceId, match, isReady, machineId, activeHostUrl, relayUrl]);
}

/** URL-only form: null for any non-`ready` status. */
export function useWorkspaceHostUrl(workspaceId: string | null): string | null {
	const target = useWorkspaceHostTarget(workspaceId);
	return target.status === "ready" ? target.url : null;
}
