import { describe, expect, test } from "bun:test";
import { folderBadge } from "./folderBadge";

describe("folderBadge", () => {
	test("takes the first letters of the first two words", () => {
		expect(folderBadge("Doa SAS", "/p/doa-sas").initials).toBe("DS");
		expect(folderBadge("Marsa Karya Digital", "/p/m").initials).toBe("MK");
		expect(folderBadge("ForecastInn", "/p/f").initials).toBe("FI");
		expect(folderBadge("viko-nexus", "/p/v").initials).toBe("VN");
		expect(folderBadge("Chronicle", "/p/c").initials).toBe("C");
	});

	test("gives each folder a steady colour from its path", () => {
		const first = folderBadge("Doa SAS", "/p/doa-sas").hue;
		expect(folderBadge("Renamed", "/p/doa-sas").hue).toBe(first);
		expect(first).toBeGreaterThanOrEqual(0);
		expect(first).toBeLessThan(360);
		expect(folderBadge("Doa SAS", "/p/other").hue).not.toBe(first);
	});
});
