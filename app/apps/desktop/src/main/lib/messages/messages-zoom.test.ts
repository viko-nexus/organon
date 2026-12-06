import { describe, expect, test } from "bun:test";
import { followHostZoom } from "./messages-zoom";

function fakeGuest(hostZoom: number | null) {
	const listeners = new Map<string, () => void>();
	const guest = {
		zoom: -2,
		hostWebContents:
			hostZoom === null
				? null
				: { isDestroyed: () => false, getZoomLevel: () => hostZoom },
		on(event: string, listener: () => void) {
			listeners.set(event, listener);
			return guest;
		},
		setZoomLevel(level: number) {
			guest.zoom = level;
		},
	};
	return { guest, navigate: () => listeners.get("did-navigate")?.() };
}

describe("followHostZoom", () => {
	test("replaces a zoom the account saved earlier with the app's zoom", () => {
		const { guest, navigate } = fakeGuest(0);
		followHostZoom(guest as unknown as Electron.WebContents);
		navigate();
		expect(guest.zoom).toBe(0);
	});

	test("leaves a page without a host window alone", () => {
		const { guest, navigate } = fakeGuest(null);
		followHostZoom(guest as unknown as Electron.WebContents);
		navigate();
		expect(guest.zoom).toBe(-2);
	});
});
