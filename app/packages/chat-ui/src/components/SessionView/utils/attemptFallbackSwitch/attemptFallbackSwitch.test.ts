import { expect, test } from "bun:test";
import { attemptFallbackSwitch } from "./attemptFallbackSwitch";

test("a blocked or failed automatic switch stays retryable until accepted", async () => {
	const moved = { current: null as string | null };
	expect(await attemptFallbackSwitch(moved, "limit", async () => false)).toBe(
		false,
	);
	expect(moved.current).toBeNull();
	expect(
		await attemptFallbackSwitch(moved, "limit", async () => {
			throw new Error("close failed");
		}),
	).toBe(false);
	expect(moved.current).toBeNull();
	expect(await attemptFallbackSwitch(moved, "limit", async () => true)).toBe(
		true,
	);
	expect(moved.current).toBe("limit");
});
