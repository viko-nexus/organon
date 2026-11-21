import { formatNumber, getActiveLocale } from "@organon/i18n/format";

export function formatDiskSize(bytes: number, locale = getActiveLocale()) {
	const megabytes = bytes / 1000 ** 2;
	return megabytes >= 1000
		? formatNumber(
				megabytes / 1000,
				{ style: "unit", unit: "gigabyte", maximumFractionDigits: 1 },
				locale,
			)
		: formatNumber(
				megabytes,
				{ style: "unit", unit: "megabyte", maximumFractionDigits: 0 },
				locale,
			);
}
