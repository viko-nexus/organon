const REFUSED = new Set([
	"geolocation",
	"midi",
	"midiSysex",
	"hid",
	"serial",
	"usb",
	"idle-detection",
	"openExternal",
	"window-management",
]);

/** Chat pages keep what calls, voice notes and sign-in use; location and device access are refused. */
export function isMessagesPermissionAllowed(permission: string): boolean {
	return !REFUSED.has(permission);
}
