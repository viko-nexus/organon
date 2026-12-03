import { expect, test } from "bun:test";
import { resolveLaunchHost } from "./resolveLaunchHost";

test("a host named by the link wins over the saved pick", () => {
	expect(
		resolveLaunchHost({
			intentHostId: "studio",
			savedHostId: "mac",
			machineId: "mac",
		}),
	).toBe("studio");
});

test("the saved pick wins over this device", () => {
	expect(
		resolveLaunchHost({
			intentHostId: null,
			savedHostId: "studio",
			machineId: "mac",
		}),
	).toBe("studio");
});

test("with nothing saved, this device", () => {
	expect(
		resolveLaunchHost({
			intentHostId: null,
			savedHostId: null,
			machineId: "mac",
		}),
	).toBe("mac");
});

test("a cloud pick, from a link or saved, falls through to this device", () => {
	expect(
		resolveLaunchHost({
			intentHostId: "cloud",
			savedHostId: "cloud",
			machineId: "mac",
		}),
	).toBe("mac");
});
