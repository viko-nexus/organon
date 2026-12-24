import { describe, expect, test } from "bun:test";
import { sidebarProjectSections } from "./sidebarProjectSections";

const project = (id: string, name: string, repoPath?: string) => ({
	id,
	name,
	repoPath,
});

// Sidebar (manual) order: the order the projects are passed in.
const projects = [
	project("organon", "organon", "/Users/me/Projects/viko-nexus/organon"),
	project("rparfume", "rparfume", "/Users/me/Projects/rparfume"),
	project("flow", "app", "/Users/me/Projects/doa-sas/flowdealing/app"),
	project(
		"bali",
		"perizinan-bali",
		"/Users/me/Projects/doa-sas/perizinan-bali",
	),
	project("cloud", "cloud-only"),
	project("akun", "akun-pajak", "/Users/me/Projects/doa-sas/akun-pajak"),
];
const settings = {
	"/Users/me/Projects": {
		folderKey: "/Users/me/Projects",
		displayName: "R Parfume",
		isCollapsed: false,
	},
	"/Users/me/Projects/doa-sas": {
		folderKey: "/Users/me/Projects/doa-sas",
		displayName: "Doa SAS",
		isCollapsed: true,
	},
};
const summary = (sections: ReturnType<typeof sidebarProjectSections>) =>
	sections.map((section) => [
		section.path.join(" / ") || null,
		section.projects.map((p) => p.id),
	]);

describe("sidebarProjectSections", () => {
	test("manual: the sidebar's folders A-Z, projects in sidebar order, loose ones last", () => {
		expect(
			summary(
				sidebarProjectSections(projects, { settings, sortMode: "manual" }),
			),
		).toEqual([
			["Doa SAS", ["bali", "akun"]],
			["Doa SAS / flowdealing", ["flow"]],
			["R Parfume", ["rparfume"]],
			["viko-nexus", ["organon"]],
			[null, ["cloud"]],
		]);
	});

	test("by name: projects A-Z, loose projects between the folders by name", () => {
		expect(
			summary(sidebarProjectSections(projects, { settings, sortMode: "name" })),
		).toEqual([
			[null, ["cloud"]],
			["Doa SAS", ["akun", "bali"]],
			["Doa SAS / flowdealing", ["flow"]],
			["R Parfume", ["rparfume"]],
			["viko-nexus", ["organon"]],
		]);
	});

	test("follows a project moved by hand", () => {
		const sections = sidebarProjectSections(projects, {
			settings,
			assignments: { organon: "/Users/me/Projects/doa-sas" },
			sortMode: "manual",
		});
		const doaSas = sections.find((s) => s.path.at(-1) === "Doa SAS");
		expect(doaSas?.projects.map((p) => p.id)).toEqual([
			"organon",
			"bali",
			"akun",
		]);
		expect(sections.some((s) => s.path.at(-1) === "viko-nexus")).toBe(false);
	});
});
