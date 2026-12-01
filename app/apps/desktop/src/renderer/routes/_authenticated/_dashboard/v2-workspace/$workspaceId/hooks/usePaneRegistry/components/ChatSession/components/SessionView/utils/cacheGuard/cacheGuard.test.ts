import { describe, expect, it } from "bun:test";
import { CACHE_TTL_MS, cacheGuard } from "./cacheGuard";

const MINUTE = 60_000;
const idle = (minutes: number) => ({ idleSinceMs: 0, now: minutes * MINUTE });

describe("cacheGuard", () => {
	it("warns a large idle chat in the last ten minutes of its cache", () => {
		expect(cacheGuard({ contextUsed: 150_000, ...idle(52) })).toEqual({
			minutesLeft: 8,
		});
		expect(cacheGuard({ contextUsed: 150_000, ...idle(59.5) })).toEqual({
			minutesLeft: 1,
		});
	});

	it("stays quiet earlier, after expiry, for small chats, or while a turn runs", () => {
		expect(cacheGuard({ contextUsed: 150_000, ...idle(30) })).toBeNull();
		expect(
			cacheGuard({ contextUsed: 150_000, idleSinceMs: 0, now: CACHE_TTL_MS }),
		).toBeNull();
		expect(cacheGuard({ contextUsed: 40_000, ...idle(55) })).toBeNull();
		expect(
			cacheGuard({ contextUsed: 150_000, idleSinceMs: null, now: 0 }),
		).toBeNull();
	});
});
