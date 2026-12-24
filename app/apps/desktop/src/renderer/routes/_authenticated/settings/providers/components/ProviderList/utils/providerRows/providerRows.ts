import type { UsageAccount } from "renderer/hooks/host-service/useHostUsageQuota";
import { visibleQuotaAgents } from "renderer/routes/_authenticated/_dashboard/usage/components/UsageView/utils/visibleQuotaAgents";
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
	/** The account's email when there is exactly one, as OpenBot shows it. */
	email?: string;
}

/** OpenBot's Providers list: signed-in providers under Connected, the rest under Other. */
export function providerRows(
	accounts: ReadonlyArray<
		Pick<UsageAccount, "agent"> & { email?: string | null }
	>,
	query = "",
): { connected: ProviderRow[]; other: ProviderRow[] } {
	const rows: ProviderRow[] = visibleQuotaAgents(accounts).map((agent) => {
		const own = accounts.filter((account) => account.agent === agent);
		const email = own.length === 1 ? own[0]?.email : null;
		return {
			id: agent,
			label: QUOTA_AGENT_LABELS[agent],
			accounts: own.length,
			...(email ? { email } : {}),
		};
	});
	const needle = query.trim().toLowerCase();
	const shown = rows.filter((row) => row.label.toLowerCase().includes(needle));
	return {
		connected: shown.filter((row) => row.accounts > 0),
		other: shown.filter((row) => row.accounts === 0),
	};
}
