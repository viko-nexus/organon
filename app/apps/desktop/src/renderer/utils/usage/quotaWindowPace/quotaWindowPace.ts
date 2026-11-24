import type { UsageQuotaWindow } from "renderer/hooks/host-service/useHostUsageQuota";

const HOUR_MS = 60 * 60 * 1000;
const DAY_MS = 24 * HOUR_MS;

/**
 * How long a window runs before it resets. The quota data names windows but
 * does not carry their length: the ids Claude reports are known, and other
 * providers put the length in the label ("30d", "Session (5h)", "Weekly").
 */
export function quotaWindowLengthMs(window: UsageQuotaWindow): number | null {
	if (window.id === "five_hour") return 5 * HOUR_MS;
	if (window.id === "seven_day" || window.id.startsWith("seven_day_")) {
		return 7 * DAY_MS;
	}
	if (window.id.startsWith("weekly")) return 7 * DAY_MS;
	const counted = /(\d+)\s*([hd])\b/i.exec(window.label);
	if (counted) {
		const amount = Number(counted[1]);
		if (amount > 0) {
			return amount * (counted[2]?.toLowerCase() === "h" ? HOUR_MS : DAY_MS);
		}
	}
	if (/\bweekly\b/i.test(window.label)) return 7 * DAY_MS;
	if (/\bdaily\b/i.test(window.label)) return DAY_MS;
	return null;
}

/**
 * The share of the window's time still to run, 0 to 100, for the tick on its
 * bar: a bar shorter than the tick is running out faster than the time.
 */
export function quotaTimeLeftPercent(
	window: UsageQuotaWindow,
	now: number,
): number | null {
	const length = quotaWindowLengthMs(window);
	if (!length || !window.resetsAt) return null;
	const left = new Date(window.resetsAt).getTime() - now;
	if (!Number.isFinite(left)) return null;
	return Math.min(100, Math.max(0, (left / length) * 100));
}
