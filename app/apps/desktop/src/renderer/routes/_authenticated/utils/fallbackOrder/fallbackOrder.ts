export interface FallbackAccount {
	agent: string;
	selection: string | null;
}

/** A login's name in the fallback order: its agent and profile folder, empty for the system login. */
export function fallbackAccountKey(account: FallbackAccount): string {
	return `${account.agent}:${account.selection ?? ""}`;
}

/**
 * The logins a chat can move between (Claude and Codex) and that can run, one
 * per profile folder, the system login first. The order stays the same when the default
 * login changes, so a chain of limits cannot go back and forth.
 */
export function switchableAccounts<
	T extends FallbackAccount & { status: string },
>(accounts: readonly T[]): T[] {
	const seen = new Set<string>();
	return accounts
		.filter(
			(account) =>
				(account.agent === "claude" || account.agent === "codex") &&
				account.status !== "signed_out" &&
				account.status !== "token_expired",
		)
		.sort((a, b) => Number(a.selection !== null) - Number(b.selection !== null))
		.filter((account) => {
			const key = fallbackAccountKey(account);
			if (seen.has(key)) return false;
			seen.add(key);
			return true;
		});
}

/**
 * The saved fallback order with each provider that has more than one login
 * shown as its logins. A plain provider key, as older orders hold, stands for
 * its logins that the order does not name, in the order given; when the order
 * names all of them, the plain key adds nothing and is left out. A login that
 * the order does not name at all goes after its provider's last entry. No
 * saved login key or other key is dropped.
 */
export function expandFallbackOrder(
	order: readonly string[],
	accounts: readonly FallbackAccount[],
): string[] {
	const loginsOf = new Map<string, string[]>();
	for (const account of accounts) {
		loginsOf.set(account.agent, [
			...(loginsOf.get(account.agent) ?? []),
			fallbackAccountKey(account),
		]);
	}
	const named = new Set(order);
	const result: string[] = [];
	for (const key of order) {
		const logins = loginsOf.get(key);
		const entries =
			logins && logins.length > 1
				? logins.filter((login) => !named.has(login))
				: [key];
		for (const entry of entries) {
			if (!result.includes(entry)) result.push(entry);
		}
	}
	for (const [agent, logins] of loginsOf) {
		if (logins.length < 2) continue;
		for (const login of logins) {
			if (result.includes(login)) continue;
			const last = result.findLastIndex(
				(entry) => entry === agent || entry.startsWith(`${agent}:`),
			);
			if (last >= 0) result.splice(last + 1, 0, login);
		}
	}
	return result;
}

/**
 * Where a provider, or one of its logins, stands in the expanded fallback
 * order, so lists elsewhere show the same order. Unlisted ones go last.
 */
export function fallbackRank(
	order: readonly string[],
	provider: string,
	loginKey?: string,
): number {
	const exact = loginKey ? order.indexOf(loginKey) : -1;
	if (exact >= 0) return exact;
	const plain = order.indexOf(provider);
	if (plain >= 0) return plain;
	const first = order.findIndex((entry) => entry.startsWith(`${provider}:`));
	return first >= 0 ? first : order.length;
}
