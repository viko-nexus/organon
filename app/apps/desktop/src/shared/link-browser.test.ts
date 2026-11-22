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
	test("opens Mail and Messages links in a tab unless the owner chose otherwise", () => {
		expect(normalizeLinksSettings(undefined)).toEqual({
			mailAndMessages: "tab",
		});
		expect(normalizeLinksSettings({ mailAndMessages: "panel" })).toEqual({
			mailAndMessages: "panel",
		});
		expect(normalizeLinksSettings({ mailAndMessages: "external" })).toEqual({
			mailAndMessages: "external",
		});
		expect(normalizeLinksSettings({ mailAndMessages: "elsewhere" })).toEqual({
			mailAndMessages: "tab",
		});
	});

	test("the first version's in-Organon choice becomes a tab", () => {
		expect(normalizeLinksSettings({ mailAndMessages: "organon" })).toEqual({
			mailAndMessages: "tab",
		});
	});
});
