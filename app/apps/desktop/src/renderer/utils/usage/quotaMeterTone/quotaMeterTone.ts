export type QuotaMeterTone = "normal" | "warning" | "danger";

export function quotaMeterTone(usedPercent: number): QuotaMeterTone {
	if (usedPercent >= 90) return "danger";
	if (usedPercent >= 70) return "warning";
	return "normal";
}

/** The share of a window still unused, 0 to 100. */
export function quotaLeftPercent(usedPercent: number): number {
	return 100 - Math.min(100, Math.max(0, usedPercent));
}

/** A window's remaining share, as the sidebar ring and its card show it. */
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
