import { expect, test } from "bun:test";
import { guardFileViewChange } from "./guardFileViewChange";

test("a cancelled dirty confirmation keeps the displayed file", async () => {
	let shown = "a";
	await guardFileViewChange(
		{},
		() => false,
		() => {
			shown = "b";
		},
	);
	expect(shown).toBe("a");
});

test("an older confirmation cannot replace a newer selection", async () => {
	const owner = {};
	let shown = "a";
	let release: (value: boolean) => void = () => undefined;
	const older = guardFileViewChange(
		owner,
		() =>
			new Promise<boolean>((resolve) => {
				release = resolve;
			}),
		() => {
			shown = "b";
		},
	);
	await guardFileViewChange(
		owner,
		() => true,
		() => {
			shown = "c";
		},
	);
	release(true);
	await older;
	expect(shown).toBe("c");
});
