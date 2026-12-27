import { afterEach, describe, expect, test } from "bun:test";
import { providerKeySecurityBin } from "./provider-key";

const nodeEnv = process.env.NODE_ENV;
afterEach(() => {
	process.env.NODE_ENV = nodeEnv;
});

describe("providerKeySecurityBin", () => {
	test("a test or dev run takes the fake that ORGANON_SECURITY_BIN names", () => {
		process.env.NODE_ENV = "test";
		expect(providerKeySecurityBin({ ORGANON_SECURITY_BIN: "/tmp/fake" })).toBe(
			"/tmp/fake",
		);
		process.env.NODE_ENV = "development";
		expect(providerKeySecurityBin({ ORGANON_SECURITY_BIN: "/tmp/fake" })).toBe(
			"/tmp/fake",
		);
		expect(providerKeySecurityBin({ ORGANON_SECURITY_BIN: "" })).toBe(
			"/usr/bin/security",
		);
		expect(providerKeySecurityBin({})).toBe("/usr/bin/security");
	});

	test("a production or unmarked run keeps the absolute path", () => {
		for (const mode of ["production", undefined]) {
			if (mode === undefined) delete process.env.NODE_ENV;
			else process.env.NODE_ENV = mode;
			expect(
				providerKeySecurityBin({ ORGANON_SECURITY_BIN: "/tmp/fake" }),
			).toBe("/usr/bin/security");
		}
	});
});
