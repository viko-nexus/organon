import { describe, expect, test } from "bun:test";
import { avatarHue, mailInitials } from "./avatar";

describe("mailInitials", () => {
	test("takes two initials from the name, else from the address", () => {
		expect(mailInitials("Ana Example", "ana@example.com")).toBe("AE");
		expect(mailInitials("", "budi.santoso@example.org")).toBe("BS");
		expect(mailInitials("", "ana@example.com")).toBe("A");
		expect(mailInitials("  ", "")).toBe("?");
	});
});

describe("avatarHue", () => {
	test("gives the same colour to the same address, within the colour wheel", () => {
		const hue = avatarHue("ana@example.com");
		expect(hue).toBe(avatarHue("ANA@example.com"));
		expect(hue).toBeGreaterThanOrEqual(0);
		expect(hue).toBeLessThan(360);
		expect(avatarHue("someone@gmail.com")).not.toBe(hue);
	});
});
