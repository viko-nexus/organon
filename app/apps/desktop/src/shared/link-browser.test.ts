import { describe, expect, test } from "bun:test";
import {
	isWebLink,
	normalizeLinksSettings,
	unwrapRedirectLink,
} from "./link-browser";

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

describe("unwrapRedirectLink", () => {
	test("opens the page a Google redirect link points to", () => {
		const target =
			"https://app.notion.com/p/chronicles/Plot-424c?source=copy_link";
		expect(
			unwrapRedirectLink(
				`https://www.google.com/url?q=${encodeURIComponent(target)}&sa=D&source=chat&ust=1&usg=x`,
			),
		).toBe(target);
		expect(
			unwrapRedirectLink(
				"https://www.google.co.id/url?url=https://example.com/a&sa=t",
			),
		).toBe("https://example.com/a");
		expect(
			unwrapRedirectLink("https://google.com/url?q=https://example.com/"),
		).toBe("https://example.com/");
	});

	test("follows a redirect link wrapped in another one", () => {
		const inner = `https://www.google.com/url?q=${encodeURIComponent("https://example.com/a?b=1")}&sa=D`;
		expect(
			unwrapRedirectLink(
				`https://www.google.com/url?q=${encodeURIComponent(inner)}&sa=D`,
			),
		).toBe("https://example.com/a?b=1");
	});

	test("keeps every other link as it is", () => {
		for (const url of [
			"https://www.google.com/search?q=https://example.com/",
			"https://www.google.com/url?q=javascript:alert(1)",
			"https://www.google.com/url?sa=D",
			"https://google.evil.com/url?q=https://example.com/",
			"https://notgoogle.com/url?q=https://example.com/",
			"https://example.com/url?q=https://other.com/",
			"mailto:a@b.com",
			"not a url",
		]) {
			expect(unwrapRedirectLink(url)).toBe(url);
		}
	});
});
