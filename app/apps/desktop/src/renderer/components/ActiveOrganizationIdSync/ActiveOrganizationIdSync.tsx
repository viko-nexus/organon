import { useEffect } from "react";
import { ACTIVE_ORG_ID_KEY } from "renderer/hooks/useSignOut";
import { authClient } from "renderer/lib/auth-client";

/** Keeps the session's active organization id in localStorage for sync readers. */
export function ActiveOrganizationIdSync() {
	const { data: session } = authClient.useSession();
	const activeOrganizationId = session?.session?.activeOrganizationId;

	useEffect(() => {
		if (session === undefined) return;

		if (activeOrganizationId) {
			localStorage.setItem(ACTIVE_ORG_ID_KEY, activeOrganizationId);
		} else {
			localStorage.removeItem(ACTIVE_ORG_ID_KEY);
		}
	}, [session, activeOrganizationId]);

	return null;
}
