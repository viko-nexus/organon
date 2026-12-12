export function currentChatAccountKey(
	agent: string,
	account?: { agent: string; selection: string | null } | null,
	providerEntryKey?: string,
): string | undefined {
	if (account?.agent === agent) return `${agent}:${account.selection ?? ""}`;
	return providerEntryKey?.startsWith(`${agent}:`)
		? providerEntryKey
		: undefined;
}

/**
 * Where a chat stands in the order: its login, else its provider's plain key,
 * else the provider's first login there, for a login that is not known yet.
 */
export function currentFallbackKey(
	order: readonly string[],
	agent: string,
	account?: string,
	providerEntryKey?: string,
): string {
	if (providerEntryKey && order.includes(providerEntryKey))
		return providerEntryKey;
	if (account && order.includes(account)) return account;
	if (order.includes(agent)) return agent;
	return order.find((key) => key.startsWith(`${agent}:`)) ?? agent;
}

/**
 * Where a chat goes when its provider hits a usage limit: the next entry
 * after it in the list, then from the top, that can run and is not out of
 * quota. Never the login the chat is on, and never a key in `left`, the ones
 * this chat already moved away from, so stale quota readings cannot loop it.
 */
export function nextFallbackProvider<
	T extends {
		key: string;
		exhausted: boolean;
		launch: { account?: string } | null;
	},
>(
	entries: readonly T[],
	currentKey: string,
	currentAccount?: string,
	left: ReadonlySet<string> = new Set(),
	/** An agent's own backup list need not hold the provider the chat started on. */
	fromTopWhenUnlisted = false,
): T | null {
	const at = entries.findIndex((entry) => entry.key === currentKey);
	if (at < 0 && !fromTopWhenUnlisted) return null;
	const ring =
		at < 0 ? entries : [...entries.slice(at + 1), ...entries.slice(0, at)];
	for (const entry of ring) {
		if (!entry.launch || entry.exhausted || left.has(entry.key)) continue;
		if (currentAccount && entry.launch.account === currentAccount) continue;
		return entry;
	}
	return null;
}
