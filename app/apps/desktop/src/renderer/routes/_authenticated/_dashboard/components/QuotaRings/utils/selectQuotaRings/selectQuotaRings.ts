import type {
	UsageAccount,
	UsageQuotaWindow,
} from "renderer/hooks/host-service/useHostUsageQuota";
import { isModelScopedWindow } from "../isModelScopedWindow";

const QUOTA_RING_AGENT_ORDER: UsageAccount["agent"][] = [
	"claude",
	"codex",
	"grok",
	"agy",
	"opencode",
];

/**
 * One ring group per provider: there are at most five, and both the sidebar
 * row (wraps) and the collapsed rail (a column) have room for them. Two hid
 * the third provider as soon as a Codex login joined Claude and Antigravity.
 */
export const MAX_QUOTA_RING_ACCOUNTS = QUOTA_RING_AGENT_ORDER.length;
const MAX_RINGS_PER_ACCOUNT = 2;

export interface QuotaRingEntry {
	account: UsageAccount;
	rings: UsageQuotaWindow[];
	/** The last reading of a login whose token waits to be renewed. */
	stale: boolean;
}

function ringWindows(windows: UsageQuotaWindow[]): UsageQuotaWindow[] {
	const accountWide = windows.filter(
		(window) =>
			Number.isFinite(window.usedPercent) && !isModelScopedWindow(window),
	);
	if (accountWide.length <= MAX_RINGS_PER_ACCOUNT) return accountWide;
	const tightest = new Set(
		[...accountWide]
			.sort((a, b) => b.usedPercent - a.usedPercent)
			.slice(0, MAX_RINGS_PER_ACCOUNT),
	);
	return accountWide.filter((window) => tightest.has(window));
}

export function selectQuotaRings(
	accounts: ReadonlyArray<UsageAccount>,
): QuotaRingEntry[] {
	return QUOTA_RING_AGENT_ORDER.flatMap((agent) => {
		const pick = (status: UsageAccount["status"]) => {
			const readable = accounts.filter(
				(account) =>
					account.agent === agent &&
					account.credentialKind === "subscription" &&
					account.status === status &&
					ringWindows(account.windows).length > 0,
			);
			return readable.find((candidate) => candidate.isDefault) ?? readable[0];
		};
		const live = pick("ok");
		const account = live ?? pick("token_stale");
		if (!account) return [];
		return [{ account, rings: ringWindows(account.windows), stale: !live }];
	}).slice(0, MAX_QUOTA_RING_ACCOUNTS);
}
