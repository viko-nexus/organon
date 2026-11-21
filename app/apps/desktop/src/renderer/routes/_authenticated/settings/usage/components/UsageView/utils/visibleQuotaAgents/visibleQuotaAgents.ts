import type { UsageAccount } from "renderer/hooks/host-service/useHostUsageQuota";

export type QuotaAgent = UsageAccount["agent"];

/** Agents whose logins Organon can add, switch, and remove. */
export type ManagedAgent = "claude" | "codex";

const AGENT_ORDER: QuotaAgent[] = [
	"claude",
	"codex",
	"grok",
	"agy",
	"opencode",
];

export function isManagedAgent(agent: QuotaAgent): agent is ManagedAgent {
	return agent === "claude" || agent === "codex";
}

/**
 * The quota panel's agent sections, in display order: every provider, signed
 * in or not, so the sections read the same. One with no login shows its empty
 * state and an Add account that says how it signs in.
 */
export function visibleQuotaAgents(
	_accounts: ReadonlyArray<Pick<UsageAccount, "agent">>,
): QuotaAgent[] {
	return [...AGENT_ORDER];
}
