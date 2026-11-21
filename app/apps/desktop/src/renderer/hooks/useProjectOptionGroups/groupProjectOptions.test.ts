import { describe, expect, test } from "bun:test";
import { groupProjectOptions } from "./groupProjectOptions";

const option = (id: string, name: string, repoPath?: string) => ({
	id,
	name,
	repoPath,
});

const projects = [
	option("flow", "app", "/p/doa-sas/flowdealing/app"),
	option("bali", "perizinan-bali", "/p/doa-sas/perizinan-bali"),
	option("akun", "akun-pajak", "/p/doa-sas/akun-pajak"),
	option("luxso", "luxso-dashboard", "/p/forecastinn/clients/luxso"),
	option("crm", "forecast-crm", "/p/forecastinn/forecast-crm"),
	option("cloud", "cloud-only"),
	option("organon", "organon", "/p/viko-nexus/organon"),
];

describe("groupProjectOptions", () => {
	test("groups by the sidebar's folder tree, names sorted inside each group", () => {
		const groups = groupProjectOptions(projects, (p) => p.repoPath, {
			settings: {
				"/p/doa-sas": {
					folderKey: "/p/doa-sas",
					displayName: "Doa SAS",
					isCollapsed: true,
				},
			},
		});
		expect(
			groups.map((group) => [group.heading, group.projects.map((p) => p.id)]),
		).toEqual([
			["Doa SAS", ["akun", "bali"]],
			["Doa SAS / flowdealing", ["flow"]],
			["forecastinn", ["crm"]],
			["forecastinn / clients", ["luxso"]],
			["viko-nexus", ["organon"]],
			[null, ["cloud"]],
		]);
	});

	test("follows a project moved to another folder by hand", () => {
		const groups = groupProjectOptions(projects, (p) => p.repoPath, {
			assignments: { organon: "/p/doa-sas" },
		});
		expect(groups[0]?.projects.map((p) => p.id)).toEqual([
			"akun",
			"organon",
			"bali",
		]);
		expect(groups.some((group) => group.heading === "viko-nexus")).toBe(false);
	});
});
