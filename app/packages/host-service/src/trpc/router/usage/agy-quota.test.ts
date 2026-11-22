import { describe, expect, it, test } from "bun:test";
import { classifyAgyToken, mapAgyQuotaWindows } from "./agy-quota";

describe("mapAgyQuotaWindows", () => {
	it("maps the four stable session and weekly buckets", () => {
		const windows = mapAgyQuotaWindows({
			groups: [
				{
					buckets: [
						{
							bucketId: "gemini-weekly",
							remainingFraction: 0.98,
							resetTime: "2026-09-01T00:00:00Z",
						},
						{
							bucketId: "gemini-5h",
							remainingFraction: 0.875,
							resetTime: "2026-08-28T20:00:00Z",
						},
					],
				},
				{
					buckets: [
						{ bucketId: "3p-weekly", remainingFraction: 0.75 },
						{ bucketId: "3p-5h", remainingFraction: 0.5 },
					],
				},
			],
		});
		expect(windows.map(({ id, usedPercent }) => [id, usedPercent])).toEqual([
			["gemini-5h", 13],
			["gemini-weekly", 2],
			["3p-5h", 50],
			["3p-weekly", 25],
		]);
	});
});

describe("classifyAgyToken", () => {
	const now = Date.parse("2026-11-22T10:30:00+08:00");
	test("an access token that has not lapsed is live", () => {
		expect(
			classifyAgyToken(
				{ token: { expiry: "2026-11-22T11:00:00+08:00", refresh_token: "r" } },
				now,
			),
		).toBe("live");
	});

	test("a lapsed access token with a refresh token renews when Antigravity next runs", () => {
		expect(
			classifyAgyToken(
				{ token: { expiry: "2026-11-22T10:23:41+08:00", refresh_token: "r" } },
				now,
			),
		).toBe("token_stale");
	});

	test("without a refresh token the sign-in is gone", () => {
		expect(
			classifyAgyToken({ token: { expiry: "2026-11-22T10:23:41+08:00" } }, now),
		).toBe("token_expired");
	});
});
