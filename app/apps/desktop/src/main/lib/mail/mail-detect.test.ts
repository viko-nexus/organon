import { describe, expect, test } from "bun:test";
import { detectMailProvider } from "./mail-detect";

describe("detectMailProvider", () => {
	test("uses the domain for public providers without a DNS lookup", async () => {
		let looked = false;
		const provider = await detectMailProvider("me@gmail.com", async () => {
			looked = true;
			return [];
		});
		expect(provider?.id).toBe("gmail");
		expect(looked).toBe(false);
	});

	test("uses MX records for a custom domain", async () => {
		const provider = await detectMailProvider("me@vikonexus.com", async () => [
			{ exchange: "mx1.hostinger.com" },
		]);
		expect(provider?.id).toBe("hostinger");
	});

	test("returns null when DNS fails or the host is unknown", async () => {
		expect(
			await detectMailProvider("me@x.com", async () => {
				throw new Error("ENOTFOUND");
			}),
		).toBeNull();
		expect(await detectMailProvider("not-an-email")).toBeNull();
	});
});
