import { describe, expect, test } from "bun:test";
import { isMessagesPermissionAllowed } from "./messages-permissions";

describe("isMessagesPermissionAllowed", () => {
	test("allows what chat pages need: microphone and camera, notifications, copy, full screen", () => {
		for (const permission of [
			"media",
			"notifications",
			"clipboard-sanitized-write",
			"fullscreen",
		]) {
			expect(isMessagesPermissionAllowed(permission)).toBe(true);
		}
	});

	test("refuses location and device access", () => {
		for (const permission of ["geolocation", "midi", "hid", "serial", "usb"]) {
			expect(isMessagesPermissionAllowed(permission)).toBe(false);
		}
	});
});
