import { expect, test } from "bun:test";
import { imagePickerOptions } from "./image-picker-options";

test("the image picker asks for an image, not an organization logo", () => {
	const options = imagePickerOptions();
	expect(options.title).toBe("Select an image");
	expect(options.message).toBe("Select an image");
	expect(options.filters).toEqual([
		{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] },
	]);
});
