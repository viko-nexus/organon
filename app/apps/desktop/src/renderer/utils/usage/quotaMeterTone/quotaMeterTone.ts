export type QuotaMeterTone = "normal" | "warning" | "danger";

export function quotaMeterTone(usedPercent: number): QuotaMeterTone {
	if (usedPercent >= 90) return "danger";
	if (usedPercent >= 70) return "warning";
	return "normal";
}

import { formatPercent } from "@organon/i18n/format";

/** The share of a window still unused, 0 to 100 (NaN for an unknown use). */
export function quotaLeftPercent(usedPercent: number): number {
	return 100 - Math.min(100, Math.max(0, usedPercent));
}

/** "31%", in the reader's locale and rounded: some providers report fractions. */
export function formatQuotaPercent(percent: number): string {
	return formatPercent(percent / 100, { maximumFractionDigits: 0 });
}

/** A window's remaining share on its bar (the ring draws it in green). */
export const QUOTA_LEFT_FILL_CLASS: Record<QuotaMeterTone, string> = {
	normal: "bg-foreground",
	warning: "bg-amber-500",
	danger: "bg-red-500",
};

export const QUOTA_LEFT_TEXT_CLASS: Record<QuotaMeterTone, string> = {
	normal: "text-foreground",
	warning: "text-amber-500",
	danger: "text-red-500",
};

export const QUOTA_METER_FILL_CLASS: Record<QuotaMeterTone, string> = {
	normal: "bg-primary",
	warning: "bg-amber-500",
	danger: "bg-red-500",
};
