import { describe, expect, test } from "bun:test";
import { localSigningIdentity, withoutTimestamp } from "./local-signing";

const found = `Policy: Code Signing
  Matching identities
  1) 6DF551309C114A0812E9053868F9C633449B3E54 "Organon Local Signing" (CSSMERR_TP_NOT_TRUSTED)
  2) 0123456789ABCDEF0123456789ABCDEF01234567 "Someone Else"
     2 identities found

  Valid identities only
     0 valid identities found`;

describe("localSigningIdentity", () => {
	test("finds the local certificate's SHA-1, trusted or not", () => {
		expect(localSigningIdentity(found)).toBe(
			"6DF551309C114A0812E9053868F9C633449B3E54",
		);
	});

	test("is null when the certificate is not in the keychain", () => {
		expect(
			localSigningIdentity(
				`  0 identities found\n\n  Valid identities only\n     0 valid identities found`,
			),
		).toBeNull();
		expect(
			localSigningIdentity(
				`  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Organon Local Signing Old"`,
			),
		).toBeNull();
	});
});

describe("withoutTimestamp", () => {
	test("keeps electron-builder's per-file options and turns the timestamp off", () => {
		const optionsForFile = withoutTimestamp((filePath) => ({
			entitlements: `${filePath}.plist`,
			hardenedRuntime: true,
			timestamp: undefined,
		}));
		expect(optionsForFile("/a.app")).toEqual({
			entitlements: "/a.app.plist",
			hardenedRuntime: true,
			timestamp: "none",
		});
	});

	test("turns the timestamp off without per-file options", () => {
		expect(withoutTimestamp(undefined)("/a.app")).toEqual({
			timestamp: "none",
		});
	});
});
