import { describe, expect, it, test } from "bun:test";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
	agyAccountId,
	classifyAgyToken,
	loadLastAgyQuota,
	mapAgyQuotaWindows,
	readingFor,
	saveLastAgyQuota,
	staleAgyWindows,
} from "./agy-quota";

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

describe("the last Antigravity quota read", () => {
	const fetchedAt = new Date("2026-11-23T05:11:00Z");
	const windows = [
		{
			id: "gemini-5h",
			label: "Session — Gemini Models",
			usedPercent: 30,
			resetsAt: new Date("2026-11-23T09:00:00Z"),
		},
		{
			id: "gemini-weekly",
			label: "Weekly — Gemini Models",
			usedPercent: 40,
			resetsAt: new Date("2026-11-29T00:00:00Z"),
		},
	];

	test("survives a restart of the host", async () => {
		const dir = await mkdtemp(join(tmpdir(), "agy-quota-"));
		try {
			const file = join(dir, "agy-quota.json");
			await saveLastAgyQuota(file, { windows, fetchedAt, account: "email:a" });
			expect(await loadLastAgyQuota(file)).toEqual({
				windows,
				fetchedAt,
				account: "email:a",
			});
		} finally {
			await rm(dir, { recursive: true, force: true });
		}
	});

	test("a missing or broken file reads as no reading", async () => {
		const dir = await mkdtemp(join(tmpdir(), "agy-quota-"));
		try {
			const file = join(dir, "agy-quota.json");
			expect(await loadLastAgyQuota(file)).toBeNull();
			await writeFile(file, "{not json");
			expect(await loadLastAgyQuota(file)).toBeNull();
			await writeFile(file, JSON.stringify({ windows: "x" }));
			expect(await loadLastAgyQuota(file)).toBeNull();
		} finally {
			await rm(dir, { recursive: true, force: true });
		}
	});

	test("holds only the quota numbers, no token", async () => {
		const dir = await mkdtemp(join(tmpdir(), "agy-quota-"));
		try {
			const file = join(dir, "agy-quota.json");
			await saveLastAgyQuota(file, {
				windows,
				fetchedAt,
				account: agyAccountId({ token: { refresh_token: "secret-refresh" } }),
			});
			const saved = await readFile(file, "utf8");
			expect(Object.keys(JSON.parse(saved))).toEqual([
				"windows",
				"fetchedAt",
				"account",
			]);
			expect(saved).not.toContain("secret-refresh");
		} finally {
			await rm(dir, { recursive: true, force: true });
		}
	});

	test("a percentage out of range is clamped", async () => {
		const dir = await mkdtemp(join(tmpdir(), "agy-quota-"));
		try {
			const file = join(dir, "agy-quota.json");
			await writeFile(
				file,
				JSON.stringify({
					windows: [
						{ id: "a", label: "a", usedPercent: -5, resetsAt: null },
						{ id: "b", label: "b", usedPercent: 140, resetsAt: null },
					],
					fetchedAt: fetchedAt.toISOString(),
					account: null,
				}),
			);
			expect(
				(await loadLastAgyQuota(file))?.windows.map((w) => w.usedPercent),
			).toEqual([0, 100]);
		} finally {
			await rm(dir, { recursive: true, force: true });
		}
	});

	test("a reading of another sign-in is not shown", () => {
		const mine = agyAccountId({ token: { refresh_token: "r1" } });
		const other = agyAccountId({ token: { refresh_token: "r2" } });
		const reading = { windows, fetchedAt, account: mine };
		expect(readingFor(reading, mine)).toBe(reading);
		expect(readingFor(reading, other)).toBeNull();
		expect(readingFor(reading, null)).toBeNull();
		expect(readingFor(null, mine)).toBeNull();
	});

	test("a sign-in is known by its email, else by a fingerprint of its refresh token", () => {
		expect(
			agyAccountId({ email: "a@x.test", token: { refresh_token: "r1" } }),
		).toBe("email:a@x.test");
		const fingerprint = agyAccountId({ token: { refresh_token: "r1" } });
		expect(fingerprint).toMatch(/^refresh:[0-9a-f]{16}$/);
		expect(fingerprint).not.toContain("r1");
		expect(agyAccountId({ token: {} })).toBeNull();
	});

	test("a window whose reset time has passed shows as unused", () => {
		const now = Date.parse("2026-11-24T15:00:00Z");
		expect(staleAgyWindows(windows, now).map((w) => w.usedPercent)).toEqual([
			0, 40,
		]);
	});
});
