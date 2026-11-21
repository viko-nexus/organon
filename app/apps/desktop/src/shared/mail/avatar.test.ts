import { describe, expect, test } from "bun:test";
import { avatarHue, mailInitials } from "./avatar";

describe("mailInitials", () => {
	test("takes two initials from the name, else from the address", () => {
		expect(mailInitials("Eko Chronicle", "eko@chronicle.rip")).toBe("EC");
		expect(mailInitials("", "eko.santoso@chronicle.rip")).toBe("ES");
		expect(mailInitials("", "eko@chronicle.rip")).toBe("E");
		expect(mailInitials("  ", "")).toBe("?");
	});
});

describe("avatarHue", () => {
	test("gives the same colour to the same address, within the colour wheel", () => {
		const hue = avatarHue("eko@chronicle.rip");
		expect(hue).toBe(avatarHue("EKO@chronicle.rip"));
		expect(hue).toBeGreaterThanOrEqual(0);
		expect(hue).toBeLessThan(360);
		expect(avatarHue("someone@gmail.com")).not.toBe(hue);
	});
});
