import { expect, test } from "bun:test";
import { normalizeResourceGuardSettings } from "./settings";

test("the guard is on unless turned off", () => {
	expect(normalizeResourceGuardSettings(undefined)).toEqual({ enabled: true });
	expect(normalizeResourceGuardSettings({ enabled: "no" })).toEqual({
		enabled: true,
	});
	expect(normalizeResourceGuardSettings({ enabled: false })).toEqual({
		enabled: false,
	});
});
