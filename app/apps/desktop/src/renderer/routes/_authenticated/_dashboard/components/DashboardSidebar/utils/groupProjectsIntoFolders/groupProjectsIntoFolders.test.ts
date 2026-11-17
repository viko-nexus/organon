import { describe, expect, test } from "bun:test";
import {
	folderKeyForRepoPath,
	folderLabel,
	groupProjectsIntoFolders,
} from "./groupProjectsIntoFolders";

const project = (id: string, repoPath?: string) => ({ id, repoPath });

describe("folderKeyForRepoPath", () => {
	test("is the directory that holds the repository", () => {
		expect(
			folderKeyForRepoPath("/Users/me/Projects/doa-sas/perizinan-bali"),
		).toBe("/Users/me/Projects/doa-sas");
		expect(
			folderKeyForRepoPath("/Users/me/Projects/doa-sas/perizinan-bali/"),
		).toBe("/Users/me/Projects/doa-sas");
		expect(folderKeyForRepoPath("C:\\code\\org\\repo")).toBe("C:/code/org");
	});

	test("is null without a path", () => {
		expect(folderKeyForRepoPath(undefined)).toBeNull();
		expect(folderKeyForRepoPath("")).toBeNull();
		expect(folderKeyForRepoPath("repo")).toBeNull();
	});
});

describe("folderLabel", () => {
	test("is the display name, else the folder's own name", () => {
		expect(folderLabel("/Users/me/Projects/doa-sas")).toBe("doa-sas");
		expect(folderLabel("/Users/me/Projects/doa-sas", "DOA SAS")).toBe(
			"DOA SAS",
		);
		expect(folderLabel("/Users/me/Projects/doa-sas", "  ")).toBe("doa-sas");
	});
});

describe("groupProjectsIntoFolders", () => {
	const projects = [
		project("nebeng", "/p/marsa-karya-digital/nebengdong"),
		project("bali", "/p/doa-sas/perizinan-bali"),
		project("organon", "/p/viko-nexus/organon"),
		project("cloud"),
		project("jakarta", "/p/doa-sas/perizinan-jakarta"),
	];

	test("groups by parent folder, folders by name, projects in their given order", () => {
		const { folders, ungrouped } = groupProjectsIntoFolders(projects);
		expect(folders.map((f) => [f.label, f.projects.map((p) => p.id)])).toEqual([
			["doa-sas", ["bali", "jakarta"]],
			["marsa-karya-digital", ["nebeng"]],
			["viko-nexus", ["organon"]],
		]);
		expect(ungrouped.map((p) => p.id)).toEqual(["cloud"]);
	});

	test("a project moved by hand goes to that folder", () => {
		const { folders } = groupProjectsIntoFolders(projects, {
			assignments: { organon: "/p/doa-sas" },
		});
		expect(folders.map((f) => [f.label, f.projects.map((p) => p.id)])).toEqual([
			["doa-sas", ["bali", "organon", "jakarta"]],
			["marsa-karya-digital", ["nebeng"]],
		]);
	});

	test("uses saved display names and collapsed state", () => {
		const { folders } = groupProjectsIntoFolders(projects, {
			settings: {
				"/p/viko-nexus": {
					folderKey: "/p/viko-nexus",
					displayName: "Viko Nexus",
					isCollapsed: true,
				},
			},
		});
		const viko = folders.find((f) => f.key === "/p/viko-nexus");
		expect(viko?.label).toBe("Viko Nexus");
		expect(viko?.isCollapsed).toBe(true);
		expect(folders.find((f) => f.key === "/p/doa-sas")?.isCollapsed).toBe(
			false,
		);
	});
});
