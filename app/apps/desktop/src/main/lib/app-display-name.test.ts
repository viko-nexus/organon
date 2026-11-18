import { describe, expect, it } from "bun:test";
import { toAppDisplayName } from "./app-display-name";

describe("toAppDisplayName", () => {
	it("keeps every app name unchanged with the default display name", () => {
		for (const name of ["Organon", "Organon Canary", "Organon (my-branch)"]) {
			expect(toAppDisplayName(name, "Organon")).toBe(name);
		}
	});

	it("swaps only the product name and keeps the suffix", () => {
		expect(toAppDisplayName("Organon", "Organon")).toBe("Organon");
		expect(toAppDisplayName("Organon Canary", "Organon")).toBe(
			"Organon Canary",
		);
		expect(toAppDisplayName("Organon (my-branch)", "Organon")).toBe(
			"Organon (my-branch)",
		);
	});

	it("leaves a name without the product name alone", () => {
		expect(toAppDisplayName("Electron", "Organon")).toBe("Electron");
	});
});
