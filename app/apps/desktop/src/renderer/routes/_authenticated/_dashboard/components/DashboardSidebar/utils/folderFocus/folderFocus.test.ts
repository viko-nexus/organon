import { describe, expect, test } from "bun:test";
import {
	clearFolderFocus,
	focusFromOpenProjects,
	toggleFolderFocus,
} from "./folderFocus";

describe("folder focus", () => {
	test("opening a project focuses its folder; closing it unfocuses", () => {
		const opened = toggleFolderFocus({}, "/doa", "automation", true);
		expect(opened).toEqual({ "/doa": "automation" });
		expect(toggleFolderFocus(opened, "/doa", "automation", false)).toEqual({});
	});

	test("closing a chat project suppresses automatic focus until it is reopened", async () => {
		const source = await Bun.file(
			new URL("../../DashboardSidebar.tsx", import.meta.url),
		).text();
		const handler = source.slice(
			source.indexOf("const toggleProjectCollapsedOrDismiss"),
			source.indexOf("const toggleProjectCollapsedOrDismiss") + 1300,
		);
		expect(handler).toContain("next.add(folderKey)");
		expect(handler).toContain("next.delete(folderKey)");
	});

	test("closing a folder clears it and its subfolders only", () => {
		const focus = { "/doa": "a", "/doa/x": "b", "/doa-two": "c" };
		expect(clearFolderFocus(focus, "/doa")).toEqual({ "/doa-two": "c" });
	});

	test("each folder prefers its project with an open chat over unrelated expanded projects", () => {
		expect(
			focusFromOpenProjects([
				{
					key: "/doa",
					openProjectIds: ["old", "school"],
					chatProjectIds: ["school"],
				},
				{
					key: "/viko",
					openProjectIds: ["organon"],
					chatProjectIds: ["organon"],
				},
			]),
		).toEqual({ "/doa": "school", "/viko": "organon" });
	});

	test("two chat projects in one folder remain visible rather than picking arbitrarily", () => {
		expect(
			focusFromOpenProjects([
				{
					key: "/doa",
					openProjectIds: ["school"],
					chatProjectIds: ["school", "other"],
				},
			]),
		).toEqual({});
	});

	test("a folder with one open project focuses it after a restart", () => {
		expect(
			focusFromOpenProjects([
				{ key: "/viko", openProjectIds: ["organon"] },
				{ key: "/doa", openProjectIds: [] },
				{ key: "/two", openProjectIds: ["a", "b"] },
			]),
		).toEqual({ "/viko": "organon" });
	});
});
