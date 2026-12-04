import { expect, test } from "bun:test";
import { fileViewDecision } from "./fileViewDecision";

test("save success allows replacing the view; conflict/error keep it", async () => {
	for (const status of ["saved", "conflict", "error", "missing"] as const) {
		expect(
			await fileViewDecision(
				{ save: async () => ({ status }), reload: async () => undefined },
				"save",
			),
		).toBe(status === "saved");
	}
});
test("cancel never reloads; discard must finish before replacing the view", async () => {
	let reloads = 0;
	const document = {
		save: async () => ({ status: "saved" }),
		reload: async () => {
			reloads++;
		},
	};
	expect(await fileViewDecision(document, "cancel")).toBe(false);
	expect(reloads).toBe(0);
	expect(await fileViewDecision(document, "discard")).toBe(true);
	expect(reloads).toBe(1);
});
test("failed save or discard prevents navigation", async () => {
	const document = {
		save: async (): Promise<{ status: string }> => {
			throw new Error("disk unavailable");
		},
		reload: async () => {
			throw new Error("read failed");
		},
	};
	expect(await fileViewDecision(document, "save")).toBe(false);
	expect(await fileViewDecision(document, "discard")).toBe(false);
});
