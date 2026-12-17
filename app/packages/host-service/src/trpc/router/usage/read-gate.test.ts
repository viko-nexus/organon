import { expect, test } from "bun:test";
import { createReadGate, isRefusal } from "./read-gate";

const MINUTE = 60_000;

test("a refused read waits longer each time, and a good one clears the wait", async () => {
	let now = 0;
	let reads = 0;
	let refused = true;
	const gate = createReadGate<string>(() => now);
	const read = () =>
		gate("token", async () => {
			reads += 1;
			return { answer: refused ? "refused" : "ok", refused };
		});
	expect(await read()).toBe("refused");
	now += 4 * MINUTE;
	expect(await read()).toBe("refused");
	expect(reads).toBe(1);
	now += MINUTE;
	await read();
	now += 9 * MINUTE;
	await read();
	expect(reads).toBe(2);
	now += 5 * 60 * MINUTE;
	for (let i = 0; i < 6; i++) {
		await read();
		now += 60 * MINUTE;
	}
	expect(reads).toBe(8);
	refused = false;
	expect(await read()).toBe("ok");
	expect(await read()).toBe("ok");
	expect(reads).toBe(10);
});

test("only the provider's refusals are spaced out", () => {
	expect([429, 500, 529].every(isRefusal)).toBe(true);
	expect([200, 401, 403, 404].some(isRefusal)).toBe(false);
});
