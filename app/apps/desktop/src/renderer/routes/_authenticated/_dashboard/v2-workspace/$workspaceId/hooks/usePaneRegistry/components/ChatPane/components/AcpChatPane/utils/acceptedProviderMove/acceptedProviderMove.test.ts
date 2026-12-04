import { expect, test } from "bun:test";
import { acceptedProviderMove } from "./acceptedProviderMove";

test("a failed account restart leaves identity, notice and fallback origin unchanged; retry commits once", () => {
	let identity = "claude:a";
	let notices = 0;
	const left = new Set<string>();
	const commit = () => {
		identity = "claude:b";
		notices++;
		left.add("claude:a");
	};
	expect(acceptedProviderMove(false, commit)).toBe(false);
	expect(identity).toBe("claude:a");
	expect(notices).toBe(0);
	expect(left.size).toBe(0);
	expect(acceptedProviderMove(true, commit)).toBe(true);
	expect(identity).toBe("claude:b");
	expect(notices).toBe(1);
	expect([...left]).toEqual(["claude:a"]);
});
