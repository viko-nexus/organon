import type {
	UsageAccount,
	UsageQuotaWindow,
} from "renderer/hooks/host-service/useHostUsageQuota";
import { dedupeUsageAccounts } from "renderer/routes/_authenticated/settings/usage/components/UsageView/utils/dedupeUsageAccounts";
import {
	fallbackAccountKey,
	fallbackRank,
} from "renderer/routes/_authenticated/utils/fallbackOrder";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";
import type { NineRouterUsageResult } from "shared/nine-router";
import { isModelScopedWindow } from "../isModelScopedWindow";

/** The order of Settings › Providers. */
const QUOTA_RING_AGENT_ORDER: UsageAccount["agent"][] = [
	"claude",
	"codex",
	"grok",
	"agy",
	"opencode",
];
const MAX_RINGS_PER_ACCOUNT = 2;

/** 9Router provider ids whose preset icon has another name. */
const NINE_ROUTER_ICON_IDS: Record<string, string> = {
	antigravity: "agy",
	"gemini-cli": "gemini",
	github: "copilot",
	cursor: "cursor-agent",
};

export interface QuotaRingEntry {
	key: string;
	/** The preset whose icon the ring shows. */
	iconId: string;
	label: string;
	/** The login: its email, else where it was found. */
	accountLabel: string;
	plan: string | null;
	windows: UsageQuotaWindow[];
	rings: UsageQuotaWindow[];
	/** The last reading of a login whose token waits to be renewed. */
	stale: boolean;
	fetchedAt: Date;
	/** The host login's agent, to open it in Settings › Providers; absent for 9Router. */
	agent?: UsageAccount["agent"];
	/** Its name in the provider fallback order. */
	fallbackKey: string;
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

/**
 * One ring group per login with a quota reading, as Settings › Providers
 * lists them: the host's logins by provider, the default first, then the
 * accounts of 9Router.
 */
export function selectQuotaRings(
	accounts: ReadonlyArray<UsageAccount>,
	nineRouter?: NineRouterUsageResult,
	/** The expanded provider fallback order; the rings follow it when given. */
	fallbackOrder: readonly string[] = [],
): QuotaRingEntry[] {
	const readable = dedupeUsageAccounts([...accounts]).filter(
		(account) =>
			account.credentialKind === "subscription" &&
			(account.status === "ok" || account.status === "token_stale") &&
			ringWindows(account.windows).length > 0,
	);
	const hostEntries = QUOTA_RING_AGENT_ORDER.flatMap((agent) =>
		readable
			.filter((account) => account.agent === agent)
			.sort((a, b) => Number(b.isDefault) - Number(a.isDefault))
			.map((account) => ({
				key: account.accountKey,
				iconId: agent,
				label: QUOTA_AGENT_LABELS[agent],
				accountLabel: account.email ?? account.sourceLabel,
				plan: account.plan,
				windows: account.windows,
				rings: ringWindows(account.windows),
				stale: account.status !== "ok",
				fetchedAt: new Date(account.fetchedAt),
				agent,
				fallbackKey: fallbackAccountKey(account),
			})),
	);
	const nineRouterEntries =
		nineRouter?.state === "ok"
			? nineRouter.accounts.flatMap((account) => {
					const windows = account.windows.map((window) => ({
						...window,
						resetsAt: window.resetsAt ? new Date(window.resetsAt) : null,
					}));
					const rings = ringWindows(windows);
					if (rings.length === 0) return [];
					return [
						{
							key: `9router:${account.id}`,
							iconId:
								NINE_ROUTER_ICON_IDS[account.provider] ?? account.provider,
							label: `9Router · ${account.providerLabel}`,
							accountLabel: account.label,
							plan: account.plan,
							windows,
							rings,
							stale: false,
							fetchedAt: new Date(nineRouter.readAt),
							fallbackKey: "9router",
						},
					];
				})
			: [];
	const rank = (entry: QuotaRingEntry) =>
		fallbackRank(fallbackOrder, entry.agent ?? "9router", entry.fallbackKey);
	return [...hostEntries, ...nineRouterEntries].sort(
		(a, b) => rank(a) - rank(b),
	);
}
