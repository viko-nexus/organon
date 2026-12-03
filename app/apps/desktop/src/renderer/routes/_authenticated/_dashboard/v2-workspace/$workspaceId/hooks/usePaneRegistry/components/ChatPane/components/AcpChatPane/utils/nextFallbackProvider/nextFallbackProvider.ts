import { fallbackAccountKey } from "renderer/routes/_authenticated/utils/fallbackOrder";

export interface FallbackCandidate {
	/** Its name in the fallback order: a preset id, "9router" for that config, or a login's key. */
	key: string;
	presetId: string;
	configId?: string;
	/** Set when the entry is one login of the provider. */
	account?: string;
	label: string;
}

/**
 * Where a chat goes when its provider hits a usage limit: the next provider
 * after it in the order that is set up and not out of quota. Never wraps back
 * to the start, so a chain of limits ends instead of looping.
 */
export function nextFallbackProvider(
	order: readonly string[],
	currentKey: string,
	candidates: readonly FallbackCandidate[],
	exhausted: ReadonlySet<string>,
): FallbackCandidate | null {
	const at = order.indexOf(currentKey);
	if (at < 0) return null;
	for (const key of order.slice(at + 1)) {
		if (exhausted.has(key)) continue;
		const candidate = candidates.find((entry) => entry.key === key);
		if (candidate) return candidate;
	}
	return null;
}

/** Fallback keys out of quota: each login at a limit, and each provider whose every working login is. */
export function exhaustedProviders(
	accounts: ReadonlyArray<{
		agent: string;
		selection: string | null;
		status: string;
		windows: ReadonlyArray<{ usedPercent: number }>;
	}>,
): Set<string> {
	const working = accounts.filter((account) => account.status === "ok");
	const atLimit = (account: (typeof working)[number]) =>
		account.windows.some((window) => window.usedPercent >= 100);
	return new Set([
		...[...new Set(working.map((account) => account.agent))].filter((agent) =>
			working.filter((account) => account.agent === agent).every(atLimit),
		),
		...working.filter(atLimit).map(fallbackAccountKey),
	]);
}
