import { useCallback } from "react";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useSetDefaultUsageAccount } from "renderer/routes/_authenticated/_dashboard/usage/hooks/useSetDefaultUsageAccount";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";
import { pickNewChatEntry } from "./pickNewChatEntry";
import { selectNewChatEntry } from "./selectNewChatEntry";

/**
 * Where a new chat starts while the provider list is on (D-88): the first
 * entry that runs as a chat and has quota, the default provider's entries
 * before the others, its login made the default first.
 * Null when the list is off or no entry fits.
 */
export function useNewChatEntry(
	hostUrl: string | null,
): (preferPresetId?: string) => Promise<ProviderEntry | null> {
	const { enabled, entries } = useProviderEntries(hostUrl);
	const { data: accounts } = useHostUsageQuota(hostUrl);
	const setDefaultAccount = useSetDefaultUsageAccount(hostUrl).mutateAsync;
	return useCallback(
		async (preferPresetId?: string) => {
			if (!enabled) return null;
			const entry = pickNewChatEntry(entries, preferPresetId);
			// shortcut: when every entry is exhausted, keep the prior default until a no-quota screen exists.
			if (!entry?.launch) return null;
			return selectNewChatEntry(entry, accounts ?? [], setDefaultAccount);
		},
		[enabled, entries, accounts, setDefaultAccount],
	);
}
