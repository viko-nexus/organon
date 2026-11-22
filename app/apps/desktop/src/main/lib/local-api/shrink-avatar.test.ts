import { describe, expect, test } from "bun:test";
import { type AvatarImage, createAvatarShrinker } from "./shrink-avatar";

function fakeImage(
	width: number,
	height: number,
): AvatarImage & {
	resizedTo: { width: number; height: number } | null;
} {
	const image = {
		resizedTo: null as { width: number; height: number } | null,
		isEmpty: () => width === 0,
		getSize: () => ({ width, height }),
		resize(size: { width: number; height: number }) {
			image.resizedTo = size;
			return fakeImage(size.width, size.height);
		},
		toPNG: () => Buffer.from("png"),
		toJPEG: () => Buffer.from("jpeg"),
	};
	return image;
}

describe("createAvatarShrinker", () => {
	test("scales a large picture down to 256 pixels on its long side", () => {
		const source = fakeImage(1024, 512);
		const shrink = createAvatarShrinker(() => source);
		expect(shrink(Buffer.from("x"), "image/jpeg")).toBe(
			`data:image/jpeg;base64,${Buffer.from("jpeg").toString("base64")}`,
		);
		expect(source.resizedTo).toMatchObject({ width: 256, height: 128 });
	});

	test("keeps PNG, and a small picture's size", () => {
		const source = fakeImage(100, 100);
		const shrink = createAvatarShrinker(() => source);
		expect(shrink(Buffer.from("x"), "image/png")).toBe(
			`data:image/png;base64,${Buffer.from("png").toString("base64")}`,
		);
		expect(source.resizedTo).toBeNull();
	});

	test("keeps a small WebP it cannot decode as it is, and refuses the rest", () => {
		const shrink = createAvatarShrinker(() => fakeImage(0, 0));
		const webp = Buffer.from("webp");
		expect(shrink(webp, "image/webp")).toBe(
			`data:image/webp;base64,${webp.toString("base64")}`,
		);
		expect(shrink(Buffer.alloc(2 * 1024 * 1024), "image/webp")).toBeNull();
		expect(shrink(Buffer.from("x"), "image/png")).toBeNull();
	});
});
