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
 * Where a chat stands in the order: its login, else its provider's plain key,
 * else the provider's first login there, for a login that is not known yet.
 */
export function currentFallbackKey(
	order: readonly string[],
	agent: string,
	account?: string,
): string {
	if (account && order.includes(account)) return account;
	if (order.includes(agent)) return agent;
	return order.find((key) => key.startsWith(`${agent}:`)) ?? agent;
}

/**
 * Where a chat goes when its provider hits a usage limit: the next provider
 * after it in the order, then from the top, that is set up and not out of
 * quota. Never the login the chat is on, and never a key in `left`, the ones
 * this chat already moved away from, so stale quota readings cannot loop it.
 */
export function nextFallbackProvider(
	order: readonly string[],
	currentKey: string,
	candidates: readonly FallbackCandidate[],
	exhausted: ReadonlySet<string>,
	currentAccount?: string,
	left: ReadonlySet<string> = new Set(),
): FallbackCandidate | null {
	const at = order.indexOf(currentKey);
	if (at < 0) return null;
	for (const key of [...order.slice(at + 1), ...order.slice(0, at)]) {
		if (exhausted.has(key) || left.has(key)) continue;
		const candidate = candidates.find((entry) => entry.key === key);
		if (candidate && !(currentAccount && candidate.account === currentAccount))
			return candidate;
	}
	return null;
}

/**
 * Fallback keys out of quota: each login whose last reading is at a limit,
 * whatever its status, and each provider whose every such login and working
 * login is at a limit.
 */
export function exhaustedProviders(
	accounts: ReadonlyArray<{
		agent: string;
		selection: string | null;
		status: string;
		windows: ReadonlyArray<{ usedPercent: number }>;
	}>,
): Set<string> {
	const atLimit = (account: (typeof accounts)[number]) =>
		account.windows.some((window) => window.usedPercent >= 100);
	const counted = accounts.filter(
		(account) => account.status === "ok" || atLimit(account),
	);
	return new Set([
		...[...new Set(counted.map((account) => account.agent))].filter((agent) =>
			counted.filter((account) => account.agent === agent).every(atLimit),
		),
		...accounts.filter(atLimit).map(fallbackAccountKey),
	]);
}
