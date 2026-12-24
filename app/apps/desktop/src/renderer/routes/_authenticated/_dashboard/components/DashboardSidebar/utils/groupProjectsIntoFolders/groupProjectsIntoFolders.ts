export interface ProjectFolderSetting {
	folderKey: string;
	displayName: string | null;
	isCollapsed: boolean;
	/** Made with "New folder" (D-67). */
	createdInApp?: boolean;
}

export interface ProjectFolder<P> {
	/** The folder's path on disk; also its identity. */
	key: string;
	label: string;
	isCollapsed: boolean;
	/** Projects directly in this folder. */
	projects: P[];
	/** Subfolders, as on disk. */
	folders: ProjectFolder<P>[];
	/** 0 for a top-level folder. */
	depth: number;
	/** Made with "New folder" (D-67): shown while empty, and can be deleted. */
	createdInApp: boolean;
}

/**
 * A hand-made move to no folder: the project shows at the top level, beside
 * the folders. Folder keys are paths, so this one never matches a folder.
 */
export const TOP_LEVEL_FOLDER_KEY = "organon:top-level";

/** The directory that holds the repository, with `/` separators. */
export function folderKeyForRepoPath(
	repoPath: string | null | undefined,
): string | null {
	if (!repoPath) return null;
	const normalized = repoPath.replaceAll("\\", "/").replace(/\/+$/, "");
	const slash = normalized.lastIndexOf("/");
	if (slash < 0) return null;
	return slash === 0 ? "/" : normalized.slice(0, slash);
}

export function folderLabel(key: string, displayName?: string | null): string {
	const name = displayName?.trim();
	if (name) return name;
	const slash = key.lastIndexOf("/");
	return slash < 0 || slash === key.length - 1 ? key : key.slice(slash + 1);
}

const segmentsOf = (key: string): string[] =>
	key === "/" ? [""] : key.split("/");

const keyOf = (segments: string[]): string =>
	segments.length === 1 && segments[0] === "" ? "/" : segments.join("/");

const parentKey = (key: string): string | null => {
	const segments = segmentsOf(key);
	return segments.length > 1 ? keyOf(segments.slice(0, -1)) : null;
};

const isUnder = (key: string, base: string): boolean =>
	base === "/"
		? key !== "/" && key.startsWith("/")
		: key.startsWith(`${base}/`);

/**
 * The folder the tree starts below. It is the deepest folder that holds every
 * project folder, unless everything sits in one subfolder of it: then that
 * subfolder is shown as the top folder, with the rest inside.
 */
function treeBase(keys: string[]): string | null {
	if (keys.length === 0) return null;
	const [first, ...rest] = keys.map(segmentsOf);
	let common = first ?? [];
	for (const segments of rest) {
		let length = 0;
		while (
			length < common.length &&
			length < segments.length &&
			common[length] === segments[length]
		) {
			length++;
		}
		common = common.slice(0, length);
	}
	const base = keyOf(common.length > 0 ? common : [""]);
	const topNames = new Set(
		keys
			.filter((key) => isUnder(key, base))
			.map((key) => segmentsOf(key)[common.length]),
	);
	if (topNames.size >= 2) return base;
	return parentKey(base) ?? base;
}

/**
 * The area a folder belongs to: a top folder of a home directory
 * (`/Users/me/Projects`, `/home/me/code`, `C:/Users/me/dev`), else the first
 * folder of the path. Each area gets its own tree, so a project outside the
 * projects folder does not push every other folder down a level.
 */
function areaOf(key: string): string {
	const segments = segmentsOf(key);
	const start = /^[A-Za-z]:$/.test(segments[0] ?? "") ? 1 : 0;
	const named = segments.slice(start).filter((segment) => segment !== "");
	const lead =
		segments.length -
		segments.slice(start).length +
		(segments[start] === "" ? 1 : 0);
	const isHome = /^(users|home)$/i.test(named[0] ?? "");
	return keyOf(segments.slice(0, lead + (isHome ? 3 : 1)));
}

const byLabel = <P>(a: ProjectFolder<P>, b: ProjectFolder<P>) =>
	a.label.localeCompare(b.label, undefined, {
		sensitivity: "base",
		numeric: true,
	}) || a.key.localeCompare(b.key);

/**
 * Groups projects into a tree of the folders that hold their repositories, as
 * on disk (decisions D-16 and D-40). A project moved by hand goes to its
 * assigned folder. Folders sort by label, subfolders come before projects, and
 * projects keep the order they were given. Projects with no path stay
 * ungrouped.
 */
export function groupProjectsIntoFolders<
	P extends { id: string; repoPath?: string | null },
>(
	projects: readonly P[],
	options: {
		assignments?: Record<string, string>;
		settings?: Record<string, ProjectFolderSetting>;
		/** Folders made with "New folder", placed even with no project in them. */
		createdFolderKeys?: readonly string[];
	} = {},
): { folders: ProjectFolder<P>[]; ungrouped: P[] } {
	const assignments = options.assignments ?? {};
	const settings = options.settings ?? {};
	// A made folder opened as a project (D-69) is that project's repository
	// now; it shows as the project, not also as an empty folder.
	const projectPaths = new Set(
		projects.flatMap((project) =>
			project.repoPath
				? [project.repoPath.replaceAll("\\", "/").replace(/\/+$/, "")]
				: [],
		),
	);
	const createdFolderKeys = (options.createdFolderKeys ?? []).filter(
		(key) => !projectPaths.has(key),
	);
	const ungrouped: P[] = [];
	const placed: Array<{ key: string; project: P }> = [];
	for (const project of projects) {
		const key =
			assignments[project.id] ?? folderKeyForRepoPath(project.repoPath);
		if (key && key !== TOP_LEVEL_FOLDER_KEY) placed.push({ key, project });
		else ungrouped.push(project);
	}

	const keysByArea = new Map<string, string[]>();
	for (const key of new Set([
		...placed.map((item) => item.key),
		...createdFolderKeys,
	])) {
		const area = areaOf(key);
		keysByArea.set(area, [...(keysByArea.get(area) ?? []), key]);
	}
	const bases = new Map(
		[...keysByArea].map(([area, keys]) => [area, treeBase(keys)]),
	);
	const byKey = new Map<string, ProjectFolder<P>>();
	const top: ProjectFolder<P>[] = [];
	const folderFor = (key: string): ProjectFolder<P> => {
		const existing = byKey.get(key);
		if (existing) return existing;
		const setting = settings[key];
		const folder: ProjectFolder<P> = {
			key,
			label: folderLabel(key, setting?.displayName),
			isCollapsed: setting?.isCollapsed ?? false,
			projects: [],
			folders: [],
			depth: 0,
			createdInApp: setting?.createdInApp ?? createdFolderKeys.includes(key),
		};
		byKey.set(key, folder);
		const parent = parentKey(key);
		const base = bases.get(areaOf(key)) ?? null;
		if (
			base !== null &&
			key !== base &&
			parent !== null &&
			parent !== base &&
			isUnder(key, base)
		) {
			folderFor(parent).folders.push(folder);
		} else {
			top.push(folder);
		}
		return folder;
	};
	for (const { key, project } of placed) folderFor(key).projects.push(project);
	for (const key of createdFolderKeys) folderFor(key);

	const settle = (folders: ProjectFolder<P>[], depth: number) => {
		folders.sort(byLabel);
		for (const folder of folders) {
			folder.depth = depth;
			settle(folder.folders, depth + 1);
		}
	};
	settle(top, 0);
	return { folders: top, ungrouped };
}

/**
 * The folder move a project added from the sidebar needs: into the folder
 * selected there, else to the top level. Null when its repository's folder
 * already is the selected one.
 */
export function newProjectFolderKey(
	selectedFolderKey: string | null,
	repoPath: string | null | undefined,
): string | null {
	if (!selectedFolderKey) return TOP_LEVEL_FOLDER_KEY;
	return selectedFolderKey === folderKeyForRepoPath(repoPath)
		? null
		: selectedFolderKey;
}

/**
 * The folder move for a project added from the sidebar's add menu, also one
 * that was already a project. A selected folder always wins: the menu says
 * the project goes there. With none selected, a project that came back keeps
 * its stored move (made by hand, or by an earlier add) and an unmoved one
 * goes to the top level, like a new project.
 */
export function addedProjectFolderKey(input: {
	selectedFolderKey: string | null;
	repoPath: string | null | undefined;
	/** False when the folder was already a project and that one came back. */
	created?: boolean;
	/** The project's stored move, if any. */
	assignedFolderKey: string | undefined;
	/** False while the stored moves have not loaded yet. */
	assignmentsLoaded: boolean;
}): string | null {
	const { selectedFolderKey, assignedFolderKey } = input;
	if (selectedFolderKey) {
		if (assignedFolderKey === selectedFolderKey) return null;
		// A move elsewhere gives way, even when the selection is its disk folder.
		if (assignedFolderKey !== undefined) return selectedFolderKey;
		return newProjectFolderKey(selectedFolderKey, input.repoPath);
	}
	// A move made by hand is never undone; unknown moves count as made.
	if (
		input.created === false &&
		(!input.assignmentsLoaded || assignedFolderKey !== undefined)
	)
		return null;
	return TOP_LEVEL_FOLDER_KEY;
}

/**
 * The folder the top-level folders sit in, such as `/Users/me/Projects`: the
 * base of the area that holds the most projects. "New folder" makes its
 * folders here. Null when no project has a path.
 */
export function projectsRootFolder(
	projects: readonly { repoPath?: string | null }[],
): string | null {
	const keysByArea = new Map<string, string[]>();
	for (const project of projects) {
		const key = folderKeyForRepoPath(project.repoPath);
		if (!key) continue;
		const area = areaOf(key);
		keysByArea.set(area, [...(keysByArea.get(area) ?? []), key]);
	}
	let largest: string[] = [];
	for (const keys of keysByArea.values()) {
		if (keys.length > largest.length) largest = keys;
	}
	return treeBase([...new Set(largest)]);
}

/** Every folder in tree order, with its depth and the labels from the top. */
export function flattenProjectFolders<P>(
	folders: readonly ProjectFolder<P>[],
	path: string[] = [],
): Array<{ folder: ProjectFolder<P>; depth: number; path: string[] }> {
	return folders.flatMap((folder) => {
		const own = [...path, folder.label];
		return [
			{ folder, depth: folder.depth, path: own },
			...flattenProjectFolders(folder.folders, own),
		];
	});
}

/** Projects of a folder and its subfolders, subfolders first. */
export function projectsInFolderTree<P>(folder: ProjectFolder<P>): P[] {
	return [
		...folder.folders.flatMap((child) => projectsInFolderTree(child)),
		...folder.projects,
	];
}

/** Keys of the collapsed folders that hold the project, top first. */
export function collapsedFoldersLeadingTo<P extends { id: string }>(
	folders: readonly ProjectFolder<P>[],
	projectId: string,
): string[] {
	return flattenProjectFolders(folders)
		.filter(
			({ folder }) =>
				folder.isCollapsed &&
				projectsInFolderTree(folder).some(
					(project) => project.id === projectId,
				),
		)
		.map(({ folder }) => folder.key);
}
