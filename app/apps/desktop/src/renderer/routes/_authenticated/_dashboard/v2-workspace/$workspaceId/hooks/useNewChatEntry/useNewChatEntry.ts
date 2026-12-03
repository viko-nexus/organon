import { acpHarnessForPreset } from "@organon/chat/core";
import { useCallback } from "react";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import { useSetDefaultUsageAccount } from "renderer/routes/_authenticated/settings/usage/hooks/useSetDefaultUsageAccount";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";
import { selectNewChatEntry } from "./selectNewChatEntry";

/**
 * Where a new chat starts while the provider list is on (D-88): the first
 * entry that runs as a chat and has quota, its login made the default first.
 * Null when the list is off or no entry fits.
 */
export function useNewChatEntry(
	hostUrl: string | null,
): () => Promise<ProviderEntry | null> {
	const { enabled, entries } = useProviderEntries(hostUrl);
	const { data: accounts } = useHostUsageQuota(hostUrl);
	const setDefaultAccount = useSetDefaultUsageAccount(hostUrl).mutateAsync;
	return useCallback(async () => {
		if (!enabled) return null;
		const entry = entries.find(
			(candidate) =>
				candidate.launch &&
				!candidate.exhausted &&
				acpHarnessForPreset(candidate.launch.presetId),
		);
		// shortcut: when every entry is exhausted, keep the prior default until a no-quota screen exists.
		if (!entry?.launch) return null;
		return selectNewChatEntry(entry, accounts ?? [], setDefaultAccount);
	}, [enabled, entries, accounts, setDefaultAccount]);
}
