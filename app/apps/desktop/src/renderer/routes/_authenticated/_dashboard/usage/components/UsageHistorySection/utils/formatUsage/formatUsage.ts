import { formatCurrency, formatDate } from "@organon/i18n/format";
import { useSettings } from "renderer/stores/settings";

export { formatTokens } from "@organon/shared/format-tokens";

/**
 * "$19,211", "$46.20", "$0.85" — whole dollars once past $100. In rupiah,
 * at the rate the owner entered, once they chose it and set a rate.
 */
export function formatUsd(usd: number): string {
	const { usageCurrency, usdToIdr } = useSettings.getState();
	if (usageCurrency === "IDR" && usdToIdr && usdToIdr > 0) {
		return formatCurrency(usd * usdToIdr, "IDR", { maximumFractionDigits: 0 });
	}
	if (usd >= 100) {
		return formatCurrency(usd, "USD", { maximumFractionDigits: 0 });
	}
	return formatCurrency(usd);
}

/** "Aug 12" from a `YYYY-MM-DD` bucket key. */
export function formatDayLabel(day: string): string {
	const [year, month, date] = day.split("-").map(Number);
	if (!year || !month || !date) return day;
	return formatDate(new Date(year, month - 1, date), {
		month: "short",
		day: "numeric",
	});
}
