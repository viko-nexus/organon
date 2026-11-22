import type { UsageAccount } from "./types";

/**
 * Antigravity renews its hour-long token whenever it runs. Reading its
 * Keychain item again is cheap, so while it is lapsed it is checked more
 * often than the shared quota cache refreshes.
 */
export const AGY_RECHECK_MS = 30_000;

export function hasLapsedAgy(accounts: readonly UsageAccount[]): boolean {
	return accounts.some(
		(account) =>
			account.agent === "agy" &&
			(account.status === "token_stale" || account.status === "token_expired"),
	);
}

/** One agent's accounts swapped for fresh ones, in the same place. */
export function replaceAgentAccounts(
	accounts: readonly UsageAccount[],
	agent: UsageAccount["agent"],
	fresh: readonly UsageAccount[],
): UsageAccount[] {
	const index = accounts.findIndex((account) => account.agent === agent);
	const others = accounts.filter((account) => account.agent !== agent);
	if (index < 0) return [...others, ...fresh];
	const before = accounts.slice(0, index).filter((a) => a.agent !== agent);
	return [...before, ...fresh, ...others.slice(before.length)];
}
