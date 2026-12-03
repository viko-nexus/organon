import { fallbackAccountKey } from "renderer/routes/_authenticated/utils/fallbackOrder";
import type { ProviderEntry } from "renderer/routes/_authenticated/utils/providerEntries";

export async function selectNewChatEntry(
	entry: ProviderEntry,
	accounts: ReadonlyArray<{
		agent: string;
		selection: string | null;
		isDefault: boolean;
	}>,
	setDefaultAccount: (input: {
		agent: "claude" | "codex";
		selection: string | null;
	}) => Promise<unknown>,
): Promise<ProviderEntry> {
	const login = accounts.find(
		(account) => fallbackAccountKey(account) === entry.launch?.account,
	);
	if (
		login &&
		!login.isDefault &&
		(login.agent === "claude" || login.agent === "codex")
	) {
		await setDefaultAccount({ agent: login.agent, selection: login.selection });
	}
	return entry;
}
