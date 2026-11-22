import { describe, expect, test } from "bun:test";
import { isWebLink, normalizeLinksSettings } from "./link-browser";

describe("isWebLink", () => {
	test("accepts http and https only", () => {
		expect(isWebLink("https://example.com/a?b=1")).toBe(true);
		expect(isWebLink("http://localhost:3000")).toBe(true);
		expect(isWebLink("mailto:a@b.com")).toBe(false);
		expect(isWebLink("javascript:alert(1)")).toBe(false);
		expect(isWebLink("file:///etc/passwd")).toBe(false);
		expect(isWebLink("not a url")).toBe(false);
	});
});

describe("normalizeLinksSettings", () => {
	test("opens Mail and Messages links in Organon unless the owner chose the default browser", () => {
		expect(normalizeLinksSettings(undefined)).toEqual({
			mailAndMessages: "organon",
		});
		expect(normalizeLinksSettings({ mailAndMessages: "external" })).toEqual({
			mailAndMessages: "external",
		});
		expect(normalizeLinksSettings({ mailAndMessages: "elsewhere" })).toEqual({
			mailAndMessages: "organon",
		});
	});
});
