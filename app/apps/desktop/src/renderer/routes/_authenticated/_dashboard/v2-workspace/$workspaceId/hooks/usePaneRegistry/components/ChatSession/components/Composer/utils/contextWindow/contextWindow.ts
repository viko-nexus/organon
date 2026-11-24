import type { SessionUsage } from "@organon/chat/protocol";
import {
	formatCompactNumber,
	formatCurrency,
	formatPercent,
} from "@organon/i18n/format";

export type ContextWindowLevel = "normal" | "warning" | "critical";

export function contextWindowLevel(usedPercent: number): ContextWindowLevel {
	if (usedPercent > 90) return "critical";
	if (usedPercent >= 75) return "warning";
	return "normal";
}

function formatTokens(tokens: number): string {
	return formatCompactNumber(tokens, { maximumFractionDigits: 1 });
}

/**
 * `newChatHintTokens`: past this many tokens, every step re-reads a large
 * context whatever the window's size, so the ring suggests a new chat.
 */
export function contextWindow(
	usage: SessionUsage,
	newChatHintTokens: number | null = null,
) {
	const usedPercent = Math.min(
		100,
		(usage.contextUsed / usage.contextSize) * 100,
	);
	const suggestsNewChat =
		newChatHintTokens !== null && usage.contextUsed >= newChatHintTokens;
	const level = contextWindowLevel(usedPercent);
	return {
		usedPercent,
		suggestsNewChat,
		level: suggestsNewChat && level === "normal" ? "warning" : level,
		percent: formatPercent(usedPercent / 100, { maximumFractionDigits: 0 }),
		used: formatTokens(usage.contextUsed),
		size: formatTokens(usage.contextSize),
		remaining: formatTokens(Math.max(0, usage.contextSize - usage.contextUsed)),
		cost:
			usage.costUsd === undefined ? null : formatCurrency(usage.costUsd, "USD"),
	};
}
