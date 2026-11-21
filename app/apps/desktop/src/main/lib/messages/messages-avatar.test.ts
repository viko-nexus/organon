import { describe, expect, test } from "bun:test";
import { checkAvatarSource, MAX_AVATAR_BYTES } from "./messages-avatar";

describe("checkAvatarSource", () => {
	test("accepts WhatsApp's media CDN, where the profile photo comes from", () => {
		expect(
			checkAvatarSource(
				"whatsapp",
				"https://media-cgk1-2.cdn.whatsapp.net/v/t61.24694-24/p.jpg?oh=1",
			)?.kind,
		).toBe("url");
		expect(
			checkAvatarSource(
				"whatsapp",
				"https://cdn.whatsapp.net.evil.example/p.jpg",
			),
		).toBeNull();
	});

	test("accepts the profile photo hosts of each service", () => {
		expect(
			checkAvatarSource(
				"whatsapp",
				"https://pps.whatsapp.net/v/t61/photo.jpg?oh=1",
			),
		).toEqual({
			kind: "url",
			url: "https://pps.whatsapp.net/v/t61/photo.jpg?oh=1",
		});
		expect(
			checkAvatarSource(
				"googlechat",
				"https://lh3.googleusercontent.com/a/xyz=s64",
			),
		).toEqual({
			kind: "url",
			url: "https://lh3.googleusercontent.com/a/xyz=s64",
		});
	});

	test("refuses other hosts, plain http and other services' hosts", () => {
		expect(
			checkAvatarSource("whatsapp", "https://evil.example/p.jpg"),
		).toBeNull();
		expect(
			checkAvatarSource("whatsapp", "http://pps.whatsapp.net/p.jpg"),
		).toBeNull();
		expect(
			checkAvatarSource("telegram", "https://lh3.googleusercontent.com/a/x"),
		).toBeNull();
		expect(checkAvatarSource("whatsapp", "not a url")).toBeNull();
	});

	test("accepts a small image as data, and refuses large or non-image data", () => {
		const png = `data:image/png;base64,${Buffer.from("png-bytes").toString("base64")}`;
		const result = checkAvatarSource("telegram", png);
		expect(result?.kind).toBe("data");
		expect(result?.kind === "data" ? result.bytes.toString() : null).toBe(
			"png-bytes",
		);
		const huge = `data:image/png;base64,${Buffer.alloc(MAX_AVATAR_BYTES + 1).toString("base64")}`;
		expect(checkAvatarSource("telegram", huge)).toBeNull();
		expect(
			checkAvatarSource("telegram", "data:text/html;base64,PGgxPg=="),
		).toBeNull();
	});
});
