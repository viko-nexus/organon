import type { UsageAccount } from "renderer/hooks/host-service/useHostUsageQuota";
import { visibleQuotaAgents } from "renderer/routes/_authenticated/settings/usage/components/UsageView/utils/visibleQuotaAgents";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";

export type ProviderId = UsageAccount["agent"] | "9router";

/** Every provider page, in list order. */
export const PROVIDER_IDS = [
	"claude",
	"codex",
	"grok",
	"agy",
	"opencode",
	"9router",
] as const satisfies readonly ProviderId[];

export interface ProviderRow {
	id: ProviderId;
	label: string;
	accounts: number;
}

/** OpenBot's Providers list: signed-in providers under Connected, the rest under Other. */
export function providerRows(
	accounts: ReadonlyArray<Pick<UsageAccount, "agent">>,
	hasNineRouter: boolean,
	query = "",
): { connected: ProviderRow[]; other: ProviderRow[] } {
	const rows: ProviderRow[] = visibleQuotaAgents(accounts).map((agent) => ({
		id: agent,
		label: QUOTA_AGENT_LABELS[agent],
		accounts: accounts.filter((account) => account.agent === agent).length,
	}));
	const nineRouter: ProviderRow = {
		id: "9router",
		label: "9Router",
		accounts: hasNineRouter ? 1 : 0,
	};
	const needle = query.trim().toLowerCase();
	const shown = [...rows, nineRouter].filter((row) =>
		row.label.toLowerCase().includes(needle),
	);
	return {
		connected: shown.filter((row) => row.accounts > 0),
		other: shown.filter((row) => row.accounts === 0),
	};
}
