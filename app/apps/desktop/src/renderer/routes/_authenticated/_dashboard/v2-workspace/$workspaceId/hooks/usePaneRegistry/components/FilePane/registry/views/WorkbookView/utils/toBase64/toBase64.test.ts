import { expect, it } from "bun:test";
import { toBase64 } from "./toBase64";

it("encodes bytes larger than one chunk", () => {
	const bytes = new Uint8Array(70_000).map((_, i) => i % 256);
	expect(
		Buffer.from(toBase64(bytes), "base64").equals(Buffer.from(bytes)),
	).toBe(true);
});
