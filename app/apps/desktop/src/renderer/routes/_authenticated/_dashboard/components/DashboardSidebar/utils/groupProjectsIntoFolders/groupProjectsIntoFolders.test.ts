import { describe, expect, test } from "bun:test";
import {
	addedProjectFolderKey,
	collapsedFoldersLeadingTo,
	flattenProjectFolders,
	folderKeyForRepoPath,
	folderLabel,
	groupProjectsIntoFolders,
	newProjectFolderKey,
	type ProjectFolder,
	projectsRootFolder,
	TOP_LEVEL_FOLDER_KEY,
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

type Node = [string, string[], Node[]];
const tree = <P extends { id: string }>(folders: ProjectFolder<P>[]): Node[] =>
	folders.map((f) => [f.label, f.projects.map((p) => p.id), tree(f.folders)]);

describe("groupProjectsIntoFolders as a tree", () => {
	const disk = [
		project("bali", "/p/doa-sas/perizinan-bali"),
		project("flow", "/p/doa-sas/flowdealing/app"),
		project("sipro-app", "/p/doa-sas/siprodev/siprodev-app"),
		project("sipro-web", "/p/doa-sas/siprodev/siprodev-web"),
		project("crm", "/p/forecastinn/forecast-crm"),
		project("luxso", "/p/forecastinn/clients/luxso"),
		project("rparfume", "/p/rparfume"),
		project("organon", "/p/viko-nexus/organon"),
	];

	test("nests folders as they are on disk, subfolders before projects", () => {
		const { folders } = groupProjectsIntoFolders(disk);
		expect(tree(folders)).toEqual([
			[
				"doa-sas",
				["bali"],
				[
					["flowdealing", ["flow"], []],
					["siprodev", ["sipro-app", "sipro-web"], []],
				],
			],
			["forecastinn", ["crm"], [["clients", ["luxso"], []]]],
			["p", ["rparfume"], []],
			["viko-nexus", ["organon"], []],
		]);
		const doaSas = folders[0];
		expect(doaSas?.depth).toBe(0);
		expect(doaSas?.folders[0]?.depth).toBe(1);
	});

	test("keeps names and collapsed state of nested folders", () => {
		const { folders } = groupProjectsIntoFolders(disk, {
			settings: {
				"/p/forecastinn/clients": {
					folderKey: "/p/forecastinn/clients",
					displayName: "Luxso Dashboard",
					isCollapsed: true,
				},
				"/p": { folderKey: "/p", displayName: "R Parfume", isCollapsed: false },
			},
		});
		const forecast = folders.find((f) => f.key === "/p/forecastinn");
		expect(forecast?.folders[0]?.label).toBe("Luxso Dashboard");
		expect(forecast?.folders[0]?.isCollapsed).toBe(true);
		expect(folders.map((f) => f.label)).toContain("R Parfume");
	});

	test("adds the folders in between that hold no project themselves", () => {
		const { folders } = groupProjectsIntoFolders([
			project("repo", "/p/acme/team/repo"),
			project("x", "/p/other/x"),
		]);
		expect(tree(folders)).toEqual([
			["acme", [], [["team", ["repo"], []]]],
			["other", ["x"], []],
		]);
	});

	test("with one organisation, its folder holds the others", () => {
		const { folders } = groupProjectsIntoFolders([
			project("bali", "/p/doa-sas/perizinan-bali"),
			project("flow", "/p/doa-sas/flowdealing/app"),
		]);
		expect(tree(folders)).toEqual([
			["doa-sas", ["bali"], [["flowdealing", ["flow"], []]]],
		]);
	});

	test("a project outside the projects folder does not move the others", () => {
		const { folders } = groupProjectsIntoFolders([
			project("bali", "/Users/me/Projects/doa-sas/perizinan-bali"),
			project("flow", "/Users/me/Projects/doa-sas/flowdealing/app"),
			project("organon", "/Users/me/Projects/viko-nexus/organon"),
			project("rparfume", "/Users/me/Projects/rparfume"),
			project("demo", "/Users/me/.organon/projects/demo"),
		]);
		expect(tree(folders)).toEqual([
			["doa-sas", ["bali"], [["flowdealing", ["flow"], []]]],
			["projects", ["demo"], []],
			["Projects", ["rparfume"], []],
			["viko-nexus", ["organon"], []],
		]);
	});

	test("lists every folder in tree order with its path, for menus", () => {
		const { folders } = groupProjectsIntoFolders(disk);
		expect(
			flattenProjectFolders(folders).map(({ folder, depth, path }) => [
				folder.key,
				depth,
				path.join(" / "),
			]),
		).toEqual([
			["/p/doa-sas", 0, "doa-sas"],
			["/p/doa-sas/flowdealing", 1, "doa-sas / flowdealing"],
			["/p/doa-sas/siprodev", 1, "doa-sas / siprodev"],
			["/p/forecastinn", 0, "forecastinn"],
			["/p/forecastinn/clients", 1, "forecastinn / clients"],
			["/p", 0, "p"],
			["/p/viko-nexus", 0, "viko-nexus"],
		]);
	});
});

describe("folders made with New folder (D-67)", () => {
	const disk = [
		project("bali", "/Users/me/Projects/doa-sas/perizinan-bali"),
		project("flow", "/Users/me/Projects/doa-sas/flowdealing/app"),
		project("crm", "/Users/me/Projects/forecastinn/forecast-crm"),
		project("demo", "/Users/me/.organon/projects/demo"),
	];

	test("the projects root is the folder the top folders sit in", () => {
		expect(projectsRootFolder(disk)).toBe("/Users/me/Projects");
		expect(projectsRootFolder([])).toBeNull();
	});

	test("an empty folder made in Organon shows at the top, marked as made here", () => {
		const { folders } = groupProjectsIntoFolders(disk, {
			createdFolderKeys: ["/Users/me/Projects/Client X"],
			settings: {
				"/Users/me/Projects/Client X": {
					folderKey: "/Users/me/Projects/Client X",
					displayName: null,
					isCollapsed: false,
					createdInApp: true,
				},
			},
		});
		const made = folders.find((folder) => folder.label === "Client X");
		expect(made?.depth).toBe(0);
		expect(made?.createdInApp).toBe(true);
		expect(made?.projects).toEqual([]);
		expect(
			folders.find((folder) => folder.label === "doa-sas")?.createdInApp,
		).toBe(false);
	});

	test("a folder made inside another one nests under it", () => {
		const { folders } = groupProjectsIntoFolders(disk, {
			createdFolderKeys: ["/Users/me/Projects/doa-sas/Archive"],
		});
		const doaSas = folders.find((folder) => folder.label === "doa-sas");
		const made = doaSas?.folders.find((folder) => folder.label === "Archive");
		expect(made?.depth).toBe(1);
		expect(made?.createdInApp).toBe(true);
		expect(folders.map((folder) => folder.label)).not.toContain("Archive");
	});

	test("a made folder opened as a project shows as that project only", () => {
		const { folders } = groupProjectsIntoFolders(
			[...disk, project("skema", "/Users/me/Projects/doa-sas/skemaplus")],
			{ createdFolderKeys: ["/Users/me/Projects/doa-sas/skemaplus"] },
		);
		const doaSas = folders.find((folder) => folder.label === "doa-sas");
		expect(doaSas?.folders.map((folder) => folder.label)).not.toContain(
			"skemaplus",
		);
		expect(doaSas?.projects.map((p) => p.id)).toContain("skema");
	});

	test("a project moved into a made folder shows inside it", () => {
		const { folders } = groupProjectsIntoFolders(disk, {
			createdFolderKeys: ["/Users/me/Projects/Client X"],
			assignments: { crm: "/Users/me/Projects/Client X" },
		});
		const made = folders.find((folder) => folder.label === "Client X");
		expect(made?.projects.map((p) => p.id)).toEqual(["crm"]);
	});
});

describe("collapsedFoldersLeadingTo", () => {
	test("lists the collapsed folders above a project, top first", () => {
		const { folders } = groupProjectsIntoFolders(
			[
				project("bekasi", "/p/doa-sas/perizinan/bekasi"),
				project("bali", "/p/doa-sas/bali"),
				project("organon", "/p/viko-nexus/organon"),
			],
			{
				settings: {
					"/p/doa-sas": {
						folderKey: "/p/doa-sas",
						displayName: null,
						isCollapsed: true,
					},
					"/p/doa-sas/perizinan": {
						folderKey: "/p/doa-sas/perizinan",
						displayName: null,
						isCollapsed: true,
					},
					"/p/viko-nexus": {
						folderKey: "/p/viko-nexus",
						displayName: null,
						isCollapsed: true,
					},
				},
			},
		);
		expect(collapsedFoldersLeadingTo(folders, "bekasi")).toEqual([
			"/p/doa-sas",
			"/p/doa-sas/perizinan",
		]);
		expect(collapsedFoldersLeadingTo(folders, "missing")).toEqual([]);
	});
});

test("folders sort A-Z with numbers in natural order", () => {
	const { folders } = groupProjectsIntoFolders([
		project("a", "/p/sprint-10/a"),
		project("b", "/p/Sprint-2/b"),
		project("c", "/p/alpha/c"),
	]);
	expect(folders.map((folder) => folder.label)).toEqual([
		"alpha",
		"Sprint-2",
		"sprint-10",
	]);
});

describe("where a newly added project goes", () => {
	// A repository right inside the projects root (rparfume) makes the root
	// itself a folder; renamed "R Parfume", it took every later project there.
	const disk = [
		project("rparfume", "/Users/me/Projects/rparfume"),
		project("chronicle", "/Users/me/Projects/chronicle/backend"),
		project("organon", "/Users/me/Projects/viko-nexus/organon"),
	];
	const settings = {
		"/Users/me/Projects": {
			folderKey: "/Users/me/Projects",
			displayName: "R Parfume",
			isCollapsed: false,
		},
	};
	const added = project("doa", "/Users/me/Projects/dibantu-doa");
	const labelOf = (
		assignments: Record<string, string>,
		id: string,
	): string | null =>
		flattenProjectFolders(
			groupProjectsIntoFolders([...disk, added], { assignments, settings })
				.folders,
		).find(({ folder }) => folder.projects.some((p) => p.id === id))?.folder
			.label ?? null;

	test("by its path alone it lands in the folder that holds the root's repositories", () => {
		expect(labelOf({}, "doa")).toBe("R Parfume");
	});

	test("with no folder selected it goes to the top level", () => {
		const key = newProjectFolderKey(null, added.repoPath);
		expect(key).toBe(TOP_LEVEL_FOLDER_KEY);
		const { ungrouped } = groupProjectsIntoFolders([...disk, added], {
			assignments: { doa: key as string },
			settings,
		});
		expect(ungrouped.map((p) => p.id)).toEqual(["doa"]);
		expect(labelOf({ doa: key as string }, "doa")).toBeNull();
	});

	test("with a folder selected it goes into that folder", () => {
		const key = newProjectFolderKey(
			"/Users/me/Projects/viko-nexus",
			added.repoPath,
		);
		expect(key).toBe("/Users/me/Projects/viko-nexus");
		expect(labelOf({ doa: key as string }, "doa")).toBe("viko-nexus");
	});

	test("needs no move when the selected folder already holds it on disk", () => {
		expect(
			newProjectFolderKey("/Users/me/Projects", added.repoPath),
		).toBeNull();
	});
});

describe("where a project added again goes", () => {
	// dibantu-doa was added before folders could be picked: it has no move
	// of its own and sits in "R Parfume" only because ~/Projects holds it.
	const repoPath = "/Users/me/Projects/dibantu-doa";

	test("an existing project shown only by its disk folder goes to the top level when re-opened with no selection", () => {
		const key = addedProjectFolderKey({
			selectedFolderKey: null,
			repoPath,
			created: false,
			assignedFolderKey: undefined,
			assignmentsLoaded: true,
		});
		expect(key).toBe(TOP_LEVEL_FOLDER_KEY);
		const { ungrouped, folders } = groupProjectsIntoFolders(
			[
				project("rparfume", "/Users/me/Projects/rparfume"),
				project("doa", repoPath),
			],
			{ assignments: { doa: key as string } },
		);
		expect(ungrouped.map((p) => p.id)).toEqual(["doa"]);
		expect(folders.flatMap((f) => f.projects.map((p) => p.id))).toEqual([
			"rparfume",
		]);
	});

	test("it goes into the selected folder like a new one", () => {
		expect(
			addedProjectFolderKey({
				selectedFolderKey: "/Users/me/Projects/viko-nexus",
				repoPath,
				created: false,
				assignedFolderKey: undefined,
				assignmentsLoaded: true,
			}),
		).toBe("/Users/me/Projects/viko-nexus");
	});

	describe("with a folder selected, the selection wins over a stored move", () => {
		const selected = "/Users/me/Projects/viko-nexus";
		const reopen = (assignedFolderKey: string | undefined, folder = selected) =>
			addedProjectFolderKey({
				selectedFolderKey: folder,
				repoPath,
				created: false,
				assignedFolderKey,
				assignmentsLoaded: true,
			});

		test("a project moved to the top level or another folder goes into the selected one", () => {
			expect(reopen(TOP_LEVEL_FOLDER_KEY)).toBe(selected);
			expect(reopen("/Users/me/Projects/doa-sas")).toBe(selected);
		});

		test("a stored move away from its disk folder gives way when that disk folder is selected", () => {
			expect(reopen(TOP_LEVEL_FOLDER_KEY, "/Users/me/Projects")).toBe(
				"/Users/me/Projects",
			);
		});

		test("no change when it already sits in the selected folder", () => {
			expect(reopen(selected)).toBeNull();
			expect(reopen(undefined, "/Users/me/Projects")).toBeNull();
		});

		test("the selection holds before the stored moves load", () => {
			expect(
				addedProjectFolderKey({
					selectedFolderKey: selected,
					repoPath,
					created: false,
					assignedFolderKey: undefined,
					assignmentsLoaded: false,
				}),
			).toBe(selected);
		});
	});

	test("with no folder selected, a project moved by hand keeps its folder", () => {
		for (const assignedFolderKey of [
			"/Users/me/Projects/viko-nexus",
			TOP_LEVEL_FOLDER_KEY,
		]) {
			expect(
				addedProjectFolderKey({
					selectedFolderKey: null,
					repoPath,
					created: false,
					assignedFolderKey,
					assignmentsLoaded: true,
				}),
			).toBeNull();
		}
	});

	test("before the stored moves load, a project that came back stays put and a new one is placed", () => {
		const input = {
			selectedFolderKey: null,
			repoPath,
			assignedFolderKey: undefined,
			assignmentsLoaded: false,
		};
		expect(addedProjectFolderKey({ ...input, created: false })).toBeNull();
		expect(addedProjectFolderKey({ ...input, created: true })).toBe(
			TOP_LEVEL_FOLDER_KEY,
		);
	});

	test("a new project is placed whatever was stored", () => {
		expect(
			addedProjectFolderKey({
				selectedFolderKey: null,
				repoPath,
				created: true,
				assignedFolderKey: undefined,
				assignmentsLoaded: true,
			}),
		).toBe(TOP_LEVEL_FOLDER_KEY);
	});
});
