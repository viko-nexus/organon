import { afterEach, describe, expect, it } from "bun:test";
import { formatCurrency } from "@organon/i18n/format";
import { useSettings } from "renderer/stores/settings";
import { formatDayLabel, formatTokens, formatUsd } from "./formatUsage";

describe("formatUsd", () => {
	it("shows cents under $100", () => {
		expect(formatUsd(46.204)).toBe("$46.20");
		expect(formatUsd(0.851)).toBe("$0.85");
	});

	it("rounds to whole dollars at $100+", () => {
		expect(formatUsd(19211.2)).toBe("$19,211");
		expect(formatUsd(100)).toBe("$100");
	});
});

describe("formatUsd in rupiah", () => {
	afterEach(() => {
		useSettings.setState({ usageCurrency: "USD", usdToIdr: null });
	});

	it("converts at the owner's rate, in whole rupiah", () => {
		useSettings.setState({ usageCurrency: "IDR", usdToIdr: 16_000 });
		expect(formatUsd(46.2)).toBe(
			formatCurrency(739_200, "IDR", { maximumFractionDigits: 0 }),
		);
	});

	it("stays in dollars until a rate is set", () => {
		useSettings.setState({ usageCurrency: "IDR", usdToIdr: null });
		expect(formatUsd(46.204)).toBe("$46.20");
		useSettings.setState({ usageCurrency: "IDR", usdToIdr: 0 });
		expect(formatUsd(46.204)).toBe("$46.20");
	});
});

describe("formatTokens", () => {
	it("scales through K/M/B", () => {
		expect(formatTokens(13_930_000_000)).toBe("13.9B");
		expect(formatTokens(4_200_000)).toBe("4.2M");
		expect(formatTokens(850_000)).toBe("850K");
		expect(formatTokens(312)).toBe("312");
	});
});

describe("formatDayLabel", () => {
	it("formats bucket keys", () => {
		expect(formatDayLabel("2026-08-12")).toMatch(/Aug 12/);
	});

	it("passes through malformed keys", () => {
		expect(formatDayLabel("garbage")).toBe("garbage");
	});
});
