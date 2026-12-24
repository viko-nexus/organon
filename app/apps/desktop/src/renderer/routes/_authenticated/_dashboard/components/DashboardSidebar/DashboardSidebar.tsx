import {
	SortableContext,
	useSortable,
	verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { useLingui } from "@lingui/react/macro";
import { OverflowFadeContainer } from "@organon/ui/overflow-fade-container";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import {
	memo,
	type KeyboardEvent as ReactKeyboardEvent,
	type MouseEvent as ReactMouseEvent,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
} from "react";
import { HiOutlineCog6Tooth } from "react-icons/hi2";
import {
	SidebarCardSlot,
	usePaymentFailedCard,
	useReleaseNotesCard,
} from "renderer/components/SidebarCardSlot";
import { UpdatesPill } from "renderer/components/UpdatesPill";
import { useMatchRoute } from "renderer/hooks/useMatchRoute";
import { useOrganonShell } from "renderer/hooks/useOrganonShell";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { useHotkeyDisplay } from "renderer/hotkeys";
import { QuotaRings } from "renderer/routes/_authenticated/_dashboard/components/QuotaRings";
import { OrganizationDropdown } from "renderer/routes/_authenticated/_dashboard/components/TopBar/components/OrganizationDropdown";
import { useDashboardSidebarState } from "renderer/routes/_authenticated/hooks/useDashboardSidebarState";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useReleaseNotesCardStore } from "renderer/stores/release-notes-card";
import { useSidebarProjectHighlightStore } from "renderer/stores/sidebar-project-highlight";
import { useSidebarSectionsCollapseStore } from "renderer/stores/sidebar-sections-collapse";
import { useSidebarSelectedFolderStore } from "renderer/stores/sidebar-selected-folder";
import { DashboardSidebarBulkActions } from "./components/DashboardSidebarBulkActions";
import { DashboardSidebarBulkDeleteMount } from "./components/DashboardSidebarBulkDeleteMount";
import { DashboardSidebarCollapsedFolder } from "./components/DashboardSidebarCollapsedFolder";
import { DashboardSidebarGithubNotice } from "./components/DashboardSidebarGithubNotice";
import { DashboardSidebarGroupStatus } from "./components/DashboardSidebarGroupStatus";
import { DashboardSidebarHeader } from "./components/DashboardSidebarHeader";
import { DashboardSidebarHiddenProjects } from "./components/DashboardSidebarHiddenProjects";
import { DashboardSidebarHoverCardOverlay } from "./components/DashboardSidebarHoverCardOverlay";
import { DashboardSidebarPinnedSection } from "./components/DashboardSidebarPinnedSection";
import { DashboardSidebarProjectFolderHeader } from "./components/DashboardSidebarProjectFolderHeader";
import { DashboardSidebarProjectSection } from "./components/DashboardSidebarProjectSection";
import { DashboardSidebarSectionRenameProvider } from "./components/DashboardSidebarSectionRenameContext";
import { DashboardSidebarSessionsSection } from "./components/DashboardSidebarSessionsSection";
import { DashboardSidebarShellHeader } from "./components/DashboardSidebarShellHeader";
import { DashboardSidebarWorkspacesHeader } from "./components/DashboardSidebarWorkspacesHeader";
import { NewProjectFolderDialog } from "./components/NewProjectFolderDialog";
import { SidebarSystemUsage } from "./components/SidebarSystemUsage";
import { useV2SetupScriptCard } from "./components/V2SetupScriptCard";
import {
	getBlockedDragProps,
	useBlockedDragNotice,
} from "./hooks/useBlockedDragNotice";
import { useDashboardSidebarData } from "./hooks/useDashboardSidebarData";
import { useDashboardSidebarShortcuts } from "./hooks/useDashboardSidebarShortcuts";
import { useMigrateLegacySidebarFolders } from "./hooks/useMigrateLegacySidebarFolders";
import { useOpenFolderAsProject } from "./hooks/useOpenFolderAsProject";
import {
	ProjectFoldersContext,
	type ProjectFoldersMenu,
	useProjectFolders,
} from "./hooks/useProjectFolders";
import { useDashboardSidebarDnd } from "./hooks/useSidebarDnd";
import { DashboardSidebarActionsProvider } from "./providers/DashboardSidebarActionsProvider";
import { DashboardSidebarDndProvider } from "./providers/DashboardSidebarDndProvider";
import { DashboardSidebarHoverProvider } from "./providers/DashboardSidebarHoverProvider";
import { DashboardSidebarSelectionProvider } from "./providers/DashboardSidebarSelectionProvider";
import {
	DashboardSidebarWorkspaceStatusProvider,
	type SidebarStatusWorkspaceRef,
} from "./providers/DashboardSidebarWorkspaceStatusProvider";
import type {
	DashboardSidebarProject,
	DashboardSidebarWorkspace,
} from "./types";
import { filterDashboardSidebarProjects } from "./utils/filterDashboardSidebarProjects";
import {
	clearFolderFocus,
	type FolderFocus,
	focusFromOpenProjects,
	toggleFolderFocus,
} from "./utils/folderFocus";
import {
	collapsedFoldersLeadingTo,
	flattenProjectFolders,
	groupProjectsIntoFolders,
	type ProjectFolder,
	projectsInFolderTree,
	projectsRootFolder,
} from "./utils/groupProjectsIntoFolders";
import { getProjectChildrenWorkspaces } from "./utils/projectChildren";
import {
	projectIdOfWorkspace,
	revealKeyOfFolder,
	revealKeyOfProject,
	revealsCollapsed,
} from "./utils/revealActiveWorkspace";
import {
	interleaveByName,
	sortDashboardSidebarProjects,
	sortProjectsByName,
} from "./utils/sortDashboardSidebarProjects";

const FOLDER_INDENT_PX = 12;

interface DashboardSidebarProps {
	isCollapsed?: boolean;
}

interface SortableProjectWrapperProps {
	project: DashboardSidebarProject;
	isCollapsed: boolean;
	isDragDisabled: boolean;
	workspaceShortcutLabels: Map<string, string>;
	onWorkspaceHover: (workspaceId: string) => void | Promise<void>;
	onToggleCollapse: (projectId: string) => void;
}

const SortableProjectWrapper = memo(function SortableProjectWrapper({
	project,
	isCollapsed,
	isDragDisabled,
	workspaceShortcutLabels,
	onWorkspaceHover,
	onToggleCollapse,
}: SortableProjectWrapperProps) {
	const { activeType } = useDashboardSidebarDnd();
	const {
		attributes,
		listeners,
		setNodeRef,
		transform,
		transition,
		isDragging,
	} = useSortable({ id: project.id, disabled: isDragDisabled });
	const isDraggingProject = activeType === "project";

	// useSortable re-renders this wrapper on every pointer move of any drag in
	// the sidebar's DndContext; the project section subtree is expensive, so
	// keep it referentially stable while only the wrapper transform changes.
	const section = useMemo(
		() => (
			<DashboardSidebarProjectSection
				project={project}
				isSidebarCollapsed={isCollapsed}
				isDraggingProject={isDraggingProject}
				workspaceShortcutLabels={workspaceShortcutLabels}
				onWorkspaceHover={onWorkspaceHover}
				onToggleCollapse={onToggleCollapse}
				dragHandleListeners={listeners}
				dragHandleAttributes={attributes}
			/>
		),
		[
			project,
			isCollapsed,
			isDraggingProject,
			workspaceShortcutLabels,
			onWorkspaceHover,
			onToggleCollapse,
			listeners,
			attributes,
		],
	);

	return (
		<div
			ref={setNodeRef}
			style={{
				transform: CSS.Translate.toString(transform),
				transition,
				opacity: isDragging ? 0.5 : undefined,
			}}
			{...getBlockedDragProps(isDragDisabled)}
		>
			{section}
		</div>
	);
});

const DashboardSidebarContent = memo(function DashboardSidebarContent({
	isCollapsed = false,
}: DashboardSidebarProps) {
	const { t } = useLingui();
	const {
		groups,
		chatProjectIds,
		hiddenProjects,
		pinnedWorkspaces,
		sessionWorkspaces,
		sessionChildren,
		githubStatus,
		refreshWorkspacePullRequest,
		toggleProjectCollapsed,
	} = useDashboardSidebarData();
	const {
		deleteSection,
		reorderProjects,
		renameSection,
		setProjectHidden,
		toggleSectionCollapsed,
	} = useDashboardSidebarState();
	const showHiddenProject = useCallback(
		(projectId: string) => setProjectHidden(projectId, false),
		[setProjectHidden],
	);
	// Converts legacy uuid-keyed folders to tag-backed folders in the
	// background; retries whenever the workspace cache changes.
	useMigrateLegacySidebarFolders();
	const navigate = useNavigate();
	const matchRoute = useMatchRoute();
	const settingsHotkey = useHotkeyDisplay("OPEN_SETTINGS").text;
	const isSettingsOpen = !!matchRoute({ to: "/settings", fuzzy: true });
	const footerRef = useRef<HTMLDivElement>(null);
	const { activeHostUrl } = useLocalHostService();
	const v2RouteMatch = matchRoute({ to: "/v2-workspace/$workspaceId" });
	const activeV2WorkspaceId = v2RouteMatch ? v2RouteMatch.workspaceId : null;
	const isOrganonShell = useOrganonShell();
	const workspacesListCollapsed = useSidebarSectionsCollapseStore(
		(s) => s.collapsed.workspaces,
	);
	const { preferences, setSidebarProjectSortMode } = useV2UserPreferences();
	const sortMode = preferences.sidebarProjectSortMode;
	const [projectFilterQuery, setProjectFilterQuery] = useState("");
	// The icon rail hides the Projects header (and its filter input); a
	// filter left active there would invisibly hide projects.
	useEffect(() => {
		if (isCollapsed) setProjectFilterQuery("");
	}, [isCollapsed]);

	// Local project order — syncs from groups, updated on drag end
	const [projectOrder, setProjectOrder] = useState(() =>
		groups.map((p) => p.id),
	);
	useEffect(() => {
		setProjectOrder((current) => {
			const next = groups.map((p) => p.id);
			return next.length === current.length &&
				next.every((id, index) => id === current[index])
				? current
				: next;
		});
	}, [groups]);

	const orderedGroups = useMemo(() => {
		const byId = new Map(groups.map((g) => [g.id, g]));
		return projectOrder
			.map((id) => byId.get(id))
			.filter((g): g is DashboardSidebarProject => g != null);
	}, [groups, projectOrder]);

	// Projects in a tree of the folders that hold their repositories (D-16,
	// D-40): folders by name, projects inside a folder in drag order (or by
	// name when sorted so).
	const projectFolders = useProjectFolders();
	const openFolderAsProject = useOpenFolderAsProject();
	const folderGrouping = useMemo(
		() =>
			groupProjectsIntoFolders(
				sortMode === "name" ? sortProjectsByName(orderedGroups) : orderedGroups,
				{
					assignments: projectFolders.assignments,
					settings: projectFolders.settings,
					createdFolderKeys: projectFolders.createdFolderKeys,
				},
			),
		[
			sortMode,
			orderedGroups,
			projectFolders.assignments,
			projectFolders.settings,
			projectFolders.createdFolderKeys,
		],
	);
	// A project pointed at (re-added folder): open what hides it, then scroll to it.
	const highlightedProjectId = useSidebarProjectHighlightStore(
		(s) => s.projectId,
	);
	const toggleSidebarSection = useSidebarSectionsCollapseStore((s) => s.toggle);
	const isHighlightedInTree = orderedGroups.some(
		(group) => group.id === highlightedProjectId,
	);
	// Latest values, read once per highlight: the folder toggles change identity
	// every render, and re-running would undo a collapse made during the flash.
	const revealLatestRef = useRef({
		folders: folderGrouping.folders,
		workspacesListCollapsed,
		toggleSidebarSection,
		toggleFolderCollapsed: projectFolders.toggleFolderCollapsed,
	});
	revealLatestRef.current = {
		folders: folderGrouping.folders,
		workspacesListCollapsed,
		toggleSidebarSection,
		toggleFolderCollapsed: projectFolders.toggleFolderCollapsed,
	};
	useEffect(() => {
		if (!highlightedProjectId || !isHighlightedInTree) return;
		const latest = revealLatestRef.current;
		if (latest.workspacesListCollapsed)
			latest.toggleSidebarSection("workspaces");
		setProjectFilterQuery("");
		for (const key of collapsedFoldersLeadingTo(
			latest.folders,
			highlightedProjectId,
		)) {
			latest.toggleFolderCollapsed(key, false);
		}
	}, [highlightedProjectId, isHighlightedInTree]);
	const scrollToHighlightedRow = useCallback(
		(node: HTMLDivElement | null) => node?.scrollIntoView({ block: "nearest" }),
		[],
	);
	// The folder picked as the target for new projects (open, clone, create,
	// template); none puts them at the top level.
	const selectedFolderKey = useSidebarSelectedFolderStore((s) => s.folderKey);
	const toggleSelectedFolder = useSidebarSelectedFolderStore((s) => s.toggle);
	const clearSelectedFolder = useSidebarSelectedFolderStore((s) => s.clear);
	const selectedFolderLabel = useMemo(
		() =>
			selectedFolderKey
				? (flattenProjectFolders(folderGrouping.folders)
						.find(({ folder }) => folder.key === selectedFolderKey)
						?.path.join(" / ") ?? null)
				: null,
		[folderGrouping, selectedFolderKey],
	);
	// A folder that went away (deleted, renamed on disk) is no target.
	useEffect(() => {
		if (selectedFolderKey && selectedFolderLabel === null)
			clearSelectedFolder();
	}, [selectedFolderKey, selectedFolderLabel, clearSelectedFolder]);
	// A click on the list's empty space or Esc clears the target folder.
	const folderSelectionHandlers = {
		onClick: (event: ReactMouseEvent<HTMLDivElement>) => {
			if (event.target === event.currentTarget) clearSelectedFolder();
		},
		onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => {
			const target = event.target as HTMLElement;
			// Menus portal out of the list; their Esc only closes the menu.
			if (
				event.key === "Escape" &&
				event.currentTarget.contains(target) &&
				!target.closest("input, textarea, [contenteditable='true']")
			) {
				clearSelectedFolder();
			}
		},
	};
	// "New folder" makes its folders where the top folders sit (D-67).
	const projectsRoot = useMemo(
		() => projectsRootFolder(orderedGroups),
		[orderedGroups],
	);
	// The folder "New Folder" makes its folder in: the projects root from the
	// header menu, or a folder's own + button. Null while the dialog is closed.
	const [newFolderParent, setNewFolderParent] = useState<string | null>(null);
	const folderedGroups = useMemo(() => {
		if (sortMode !== "name") {
			return [
				...folderGrouping.folders.flatMap((folder) =>
					projectsInFolderTree(folder),
				),
				...folderGrouping.ungrouped,
			];
		}
		// By name, folders and projects mix A-Z, so shortcuts follow the rows.
		const inNameOrder = (
			folders: ProjectFolder<DashboardSidebarProject>[],
			projects: DashboardSidebarProject[],
		): DashboardSidebarProject[] =>
			interleaveByName([
				...folders.map((folder) => ({
					name: folder.label,
					rows: inNameOrder(folder.folders, folder.projects),
				})),
				...projects.map((project) => ({ name: project.name, rows: [project] })),
			]);
		return inNameOrder(folderGrouping.folders, folderGrouping.ungrouped);
	}, [folderGrouping, sortMode]);
	const folderByProjectId = useMemo(() => {
		const byId = new Map<string, ProjectFolder<DashboardSidebarProject>>();
		for (const { folder } of flattenProjectFolders(folderGrouping.folders)) {
			for (const project of folder.projects) byId.set(project.id, folder);
		}
		return byId;
	}, [folderGrouping]);

	const projectFoldersMenu = useMemo<ProjectFoldersMenu>(
		() => ({
			folders: flattenProjectFolders(folderGrouping.folders).map(
				({ folder, path }) => ({ key: folder.key, label: path.join(" / ") }),
			),
			folderKeyOf: (projectId) => folderByProjectId.get(projectId)?.key ?? null,
			isMovedByHand: (projectId) => projectId in projectFolders.assignments,
			assignProject: projectFolders.assignProject,
		}),
		[
			folderGrouping,
			folderByProjectId,
			projectFolders.assignments,
			projectFolders.assignProject,
		],
	);

	// Sort, then filter, as derived views: `orderedGroups` and the persisted
	// tabOrder stay untouched, so Manual restores the drag order exactly.
	const sortedGroups = useMemo(
		() =>
			sortMode === "manual"
				? folderedGroups
				: sortDashboardSidebarProjects(folderedGroups, sortMode),
		[sortMode, folderedGroups],
	);
	const displayedGroups = useMemo(
		() => filterDashboardSidebarProjects(sortedGroups, projectFilterQuery),
		[sortedGroups, projectFilterQuery],
	);
	const trimmedFilterQuery = projectFilterQuery.trim();
	const isFilterActive = trimmedFilterQuery !== "";
	// The sort modes only reorder rows inside a project, so the project list
	// is still the manual order and stays draggable; only a filter, which
	// hides projects outright, makes a project drop unsafe to commit.
	// By name, a drag would change an order the list does not show.
	const isProjectDragDisabled = isFilterActive || sortMode === "name";
	// The open workspace's folders and project show open, so its row is on
	// screen (and scrolls into view); the saved collapse state is untouched.
	const activeProjectId = useMemo(
		() => projectIdOfWorkspace(sortedGroups, activeV2WorkspaceId),
		[sortedGroups, activeV2WorkspaceId],
	);
	// Rows closed again by hand stay closed until another workspace opens.
	const [dismissedReveals, setDismissedReveals] = useState<{
		workspaceId: string | null;
		keys: ReadonlySet<string>;
	}>({ workspaceId: activeV2WorkspaceId, keys: new Set() });
	// Opening another workspace forgets them, so coming back reveals afresh
	// whatever order the workspaces were visited in.
	if (dismissedReveals.workspaceId !== activeV2WorkspaceId) {
		setDismissedReveals({ workspaceId: activeV2WorkspaceId, keys: new Set() });
	}
	const dismissed = useMemo(
		() =>
			dismissedReveals.workspaceId === activeV2WorkspaceId
				? dismissedReveals.keys
				: new Set<string>(),
		[dismissedReveals, activeV2WorkspaceId],
	);
	const dismissReveal = useCallback(
		(key: string) =>
			setDismissedReveals({
				workspaceId: activeV2WorkspaceId,
				keys: new Set([...dismissed, key]),
			}),
		[activeV2WorkspaceId, dismissed],
	);
	const isProjectRevealed = useCallback(
		(project: DashboardSidebarProject) =>
			revealsCollapsed(
				project.isCollapsed,
				project.id === activeProjectId,
				revealKeyOfProject(project.id),
				dismissed,
			),
		[activeProjectId, dismissed],
	);
	// Folder key -> the project opened in it; its siblings hide until the
	// project or the folder closes again. Not saved.
	const [focusedProjects, setFocusedProjects] = useState<FolderFocus>({});
	// A project moved out of its folder, or removed, no longer focuses it.
	useEffect(() => {
		setFocusedProjects((current) => {
			const next = Object.fromEntries(
				Object.entries(current).filter(
					([folderKey, projectId]) =>
						folderByProjectId.get(projectId)?.key === folderKey,
				),
			);
			return Object.keys(next).length === Object.keys(current).length
				? current
				: next;
		});
	}, [folderByProjectId]);
	// Folders closed and reopened by hand show all their projects until one opens.
	const [unfocusedFolders, setUnfocusedFolders] = useState<ReadonlySet<string>>(
		() => new Set(),
	);
	// A folder with exactly one open project focuses it by default, so the focus
	// also holds after a restart; a choice made by hand wins.
	const effectiveFocus = useMemo<FolderFocus>(
		() => ({
			...focusFromOpenProjects(
				flattenProjectFolders(folderGrouping.folders)
					.filter(
						({ folder }) =>
							![...unfocusedFolders].some(
								(key) => folder.key === key || folder.key.startsWith(`${key}/`),
							),
					)
					.map(({ folder }) => ({
						key: folder.key,
						chatProjectIds: folder.projects
							.filter((project) => chatProjectIds.has(project.id))
							.map((project) => project.id),
						openProjectIds: folder.projects
							// An expanded project with no workspaces looks closed; it does not count.
							.filter(
								(project) =>
									(!project.isCollapsed || isProjectRevealed(project)) &&
									getProjectChildrenWorkspaces(project.children).length > 0,
							)
							.map((project) => project.id),
					})),
			),
			...focusedProjects,
		}),
		[
			folderGrouping,
			unfocusedFolders,
			isProjectRevealed,
			focusedProjects,
			chatProjectIds,
		],
	);
	const toggleProjectCollapsedOrDismiss = useCallback(
		(projectId: string) => {
			const project = sortedGroups.find((group) => group.id === projectId);
			const folderKey = folderByProjectId.get(projectId)?.key;
			if (folderKey && project && !isFilterActive) {
				const opens = project.isCollapsed && !isProjectRevealed(project);
				setFocusedProjects((current) =>
					toggleFolderFocus(current, folderKey, projectId, opens),
				);
				setUnfocusedFolders((current) => {
					const next = new Set(current);
					if (opens) next.delete(folderKey);
					else next.add(folderKey);
					return next;
				});
			}
			if (project && isProjectRevealed(project)) {
				dismissReveal(revealKeyOfProject(projectId));
				return;
			}
			toggleProjectCollapsed(projectId);
		},
		[
			sortedGroups,
			folderByProjectId,
			isFilterActive,
			isProjectRevealed,
			dismissReveal,
			toggleProjectCollapsed,
		],
	);

	// Folder headers with their subfolders and projects; a collapsed folder
	// hides what it holds unless a filter is showing matches. The icon rail
	// shows one button per top-level folder instead.
	const renderedRows = useMemo(() => {
		type Row =
			| {
					type: "folder";
					folder: ProjectFolder<DashboardSidebarProject>;
					depth: number;
					/** Collapsed, but shown open because it leads to the open workspace. */
					isRevealed: boolean;
			  }
			| { type: "railFolder"; folder: ProjectFolder<DashboardSidebarProject> }
			| { type: "project"; project: DashboardSidebarProject; depth: number };
		const order = new Map(
			displayedGroups.map((project, index) => [project.id, index]),
		);
		const shown = (projects: readonly DashboardSidebarProject[]) =>
			projects
				.filter((project) => order.has(project.id))
				.sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
		const ungrouped: Row[] = shown(folderGrouping.ungrouped).map((project) => ({
			type: "project",
			project: isProjectRevealed(project)
				? { ...project, isCollapsed: false }
				: project,
			depth: 0,
		}));
		if (isCollapsed) {
			return [
				...folderGrouping.folders.flatMap((folder): Row[] =>
					shown(projectsInFolderTree(folder)).length > 0
						? [{ type: "railFolder", folder }]
						: [],
				),
				...ungrouped,
			];
		}
		const projectRow = (
			project: DashboardSidebarProject,
			depth: number,
		): Row => ({
			type: "project",
			project: isProjectRevealed(project)
				? { ...project, isCollapsed: false }
				: project,
			depth,
		});
		const walk = (folder: ProjectFolder<DashboardSidebarProject>): Row[] => {
			const children = folder.folders.map((child) => ({
				name: child.label,
				rows: walk(child),
			}));
			const inner = children.flatMap((child) => child.rows);
			const own = shown(folder.projects);
			// A folder made with "New folder" shows while empty, but not in a search.
			const keepsEmpty = folder.createdInApp && !isFilterActive;
			if (inner.length === 0 && own.length === 0 && !keepsEmpty) return [];
			const isRevealed = revealsCollapsed(
				folder.isCollapsed,
				activeProjectId !== null &&
					projectsInFolderTree(folder).some(
						(project) => project.id === activeProjectId,
					),
				revealKeyOfFolder(folder.key),
				dismissed,
			);
			const header: Row = {
				type: "folder",
				folder,
				depth: folder.depth,
				isRevealed,
			};
			if (folder.isCollapsed && !isFilterActive && !isRevealed) return [header];
			const focusId = effectiveFocus[folder.key];
			// The open workspace's project always shows, even if a sibling has focus.
			const opensElsewhere =
				activeProjectId !== null &&
				activeProjectId !== focusId &&
				projectsInFolderTree(folder).some(
					(project) => project.id === activeProjectId,
				);
			const focused =
				isFilterActive || opensElsewhere
					? undefined
					: own.find((project) => project.id === focusId);
			if (focused) return [header, projectRow(focused, folder.depth + 1)];
			if (sortMode === "name") {
				return [
					header,
					...interleaveByName([
						...children,
						...own.map((project) => ({
							name: project.name,
							rows: [projectRow(project, folder.depth + 1)],
						})),
					]),
				];
			}
			return [
				header,
				...inner,
				...own.map((project) => projectRow(project, folder.depth + 1)),
			];
		};
		if (sortMode === "name") {
			return interleaveByName([
				...folderGrouping.folders.map((folder) => ({
					name: folder.label,
					rows: walk(folder),
				})),
				...ungrouped.map((row) => ({
					name: row.type === "project" ? row.project.name : "",
					rows: [row],
				})),
			]);
		}
		return [...folderGrouping.folders.flatMap(walk), ...ungrouped];
	}, [
		displayedGroups,
		folderGrouping,
		isCollapsed,
		isFilterActive,
		activeProjectId,
		dismissed,
		isProjectRevealed,
		sortMode,
		effectiveFocus,
	]);
	const renderedProjectIds = useMemo(
		() =>
			renderedRows.flatMap((row) =>
				row.type === "project" ? [row.project.id] : [],
			),
		[renderedRows],
	);
	const isChildDragDisabled = sortMode !== "manual" || isFilterActive;
	useBlockedDragNotice({
		reason: isFilterActive ? "filter" : sortMode !== "manual" ? "sort" : null,
		onSwitchToManualOrder: () => setSidebarProjectSortMode("manual"),
		onClearFilter: () => {
			setProjectFilterQuery("");
		},
	});

	// Sorted but unfiltered, so ⌘1–⌘9 targets stay put while typing a query.
	// The filtered view expands matches through derived objects, so a jump
	// must not toggle the persisted collapse state while it is active.
	const workspaceShortcutLabels = useDashboardSidebarShortcuts(
		sortedGroups,
		sessionWorkspaces,
		sessionChildren,
		{ revealCollapsed: !isFilterActive, pinnedWorkspaces },
	);
	// Scoped to what the filter actually shows — select-all and range-select
	// must not reach rows the filter is hiding.
	const selectableWorkspaceIds = useMemo(() => {
		const ids = new Set<string>();
		const addWorkspace = (workspace: DashboardSidebarWorkspace) => {
			if (
				workspace.type === "worktree" &&
				workspace.pendingTransaction?.type !== "insert"
			) {
				ids.add(workspace.id);
			}
		};
		for (const project of displayedGroups) {
			for (const child of project.children) {
				if (child.type === "workspace") {
					addWorkspace(child.workspace);
					continue;
				}
				// Members of collapsed groups are hidden and unclickable; keeping
				// them selected would leave invisible rows armed for bulk actions
				// (including Delete), so collapsing prunes them from the selection.
				if (child.section.isCollapsed) continue;
				for (const workspace of child.section.workspaces) {
					addWorkspace(workspace);
				}
			}
		}
		return ids;
	}, [displayedGroups]);

	// Every workspace the sidebar can render (pinned, sessions, project rows) —
	// the status provider fans out bindings queries and event subscriptions for
	// these once, instead of per row. Deliberately unfiltered so subscriptions
	// don't churn per keystroke.
	const statusWorkspaces = useMemo<SidebarStatusWorkspaceRef[]>(() => {
		const byId = new Map<string, SidebarStatusWorkspaceRef>();
		for (const workspace of pinnedWorkspaces) {
			byId.set(workspace.id, { id: workspace.id, hostId: workspace.hostId });
		}
		for (const workspace of sessionWorkspaces) {
			byId.set(workspace.id, { id: workspace.id, hostId: workspace.hostId });
		}
		for (const project of orderedGroups) {
			for (const workspace of getProjectChildrenWorkspaces(project.children)) {
				byId.set(workspace.id, { id: workspace.id, hostId: workspace.hostId });
			}
		}
		return [...byId.values()];
	}, [pinnedWorkspaces, sessionWorkspaces, orderedGroups]);

	const activeV2Project = useMemo(() => {
		if (!activeV2WorkspaceId) return null;
		// A pinned active workspace renders outside its project group, so
		// resolve its project by id instead.
		const pinned = pinnedWorkspaces.find(
			(workspace) => workspace.id === activeV2WorkspaceId,
		);
		if (pinned) {
			return groups.find((project) => project.id === pinned.projectId) ?? null;
		}
		for (const project of groups) {
			for (const child of project.children) {
				if (
					child.type === "workspace" &&
					child.workspace.id === activeV2WorkspaceId
				) {
					return project;
				}
				if (child.type === "section") {
					for (const ws of child.section.workspaces) {
						if (ws.id === activeV2WorkspaceId) return project;
					}
				}
			}
		}
		return null;
	}, [groups, pinnedWorkspaces, activeV2WorkspaceId]);

	// Ordered by priority for the single card slot below — blocking first,
	// then actionable, then nags.
	const paymentFailedCard = usePaymentFailedCard();
	const setupScriptCard = useV2SetupScriptCard({
		hostUrl: activeHostUrl,
		projectId: activeV2Project?.id ?? null,
		projectName: activeV2Project?.name ?? null,
	});
	// Its steps (remote access, mobile, automations) need the cloud service.
	const gettingStartedCard = null;
	const releaseNotesCard = useReleaseNotesCard();
	const isPreviewingReleaseNotes = useReleaseNotesCardStore(
		(s) => s.isPreviewing,
	);

	const handleReorderProjects = useCallback(
		(reordered: string[]) => {
			setProjectOrder(reordered);
			reorderProjects(reordered);
		},
		[reorderProjects],
	);

	const workspaceList = (
		<>
			<DashboardSidebarPinnedSection
				pinnedWorkspaces={pinnedWorkspaces}
				isCollapsed={isCollapsed}
				onWorkspaceHover={refreshWorkspacePullRequest}
			/>
			<DashboardSidebarSessionsSection
				sessionWorkspaces={sessionWorkspaces}
				isCollapsed={isCollapsed}
				workspaceShortcutLabels={workspaceShortcutLabels}
				onWorkspaceHover={refreshWorkspacePullRequest}
				onDeleteSection={deleteSection}
				onRenameSection={renameSection}
				onToggleSectionCollapse={toggleSectionCollapsed}
			/>
			{!isCollapsed && (
				<div className="mt-3 first:mt-0">
					<DashboardSidebarBulkActions projects={orderedGroups}>
						<DashboardSidebarWorkspacesHeader
							sortMode={sortMode}
							onSortModeChange={setSidebarProjectSortMode}
							filterQuery={projectFilterQuery}
							onFilterQueryChange={setProjectFilterQuery}
							targetFolderLabel={selectedFolderLabel}
							onNewFolder={
								projectsRoot
									? () => setNewFolderParent(projectsRoot)
									: undefined
							}
						/>
					</DashboardSidebarBulkActions>
				</div>
			)}
			{(isCollapsed || !workspacesListCollapsed) && (
				<ProjectFoldersContext.Provider value={projectFoldersMenu}>
					<SortableContext
						items={renderedProjectIds}
						strategy={verticalListSortingStrategy}
					>
						{renderedRows.map((row) =>
							row.type === "folder" ? (
								<div
									key={`folder:${row.folder.key}`}
									style={{ paddingLeft: row.depth * FOLDER_INDENT_PX }}
								>
									<DashboardSidebarProjectFolderHeader
										folderKey={row.folder.key}
										label={row.folder.label}
										isSelected={row.folder.key === selectedFolderKey}
										onSelect={toggleSelectedFolder}
										isCollapsed={
											row.folder.isCollapsed &&
											!isFilterActive &&
											!row.isRevealed
										}
										onToggleCollapse={(folderKey, nextCollapsed) => {
											if (nextCollapsed) {
												setFocusedProjects((current) =>
													clearFolderFocus(current, folderKey),
												);
												setUnfocusedFolders(
													(current) => new Set([...current, folderKey]),
												);
											}
											if (row.isRevealed && nextCollapsed) {
												dismissReveal(revealKeyOfFolder(folderKey));
												return;
											}
											projectFolders.toggleFolderCollapsed(
												folderKey,
												nextCollapsed,
											);
										}}
										status={
											row.folder.isCollapsed &&
											!isFilterActive &&
											!row.isRevealed ? (
												<DashboardSidebarGroupStatus
													workspaceIds={projectsInFolderTree(
														row.folder,
													).flatMap((project) =>
														getProjectChildrenWorkspaces(project.children).map(
															(workspace) => workspace.id,
														),
													)}
												/>
											) : undefined
										}
										onRename={projectFolders.renameFolder}
										onNewFolder={setNewFolderParent}
										// A folder made here that is not a project yet can open
										// with files and a chat, by its own button (D-69).
										onOpenWithChat={
											row.folder.createdInApp &&
											row.folder.projects.length === 0 &&
											row.folder.folders.length === 0
												? openFolderAsProject
												: undefined
										}
										// Only an empty folder made here can go (D-67).
										onDelete={
											row.folder.createdInApp &&
											row.folder.projects.length === 0 &&
											row.folder.folders.length === 0
												? projectFolders.deleteFolder
												: undefined
										}
									/>
								</div>
							) : row.type === "railFolder" ? (
								<DashboardSidebarCollapsedFolder
									key={`rail:${row.folder.key}`}
									folder={row.folder}
									workspaceShortcutLabels={workspaceShortcutLabels}
									onWorkspaceHover={refreshWorkspacePullRequest}
								/>
							) : (
								<div
									key={row.project.id}
									ref={
										row.project.id === highlightedProjectId
											? scrollToHighlightedRow
											: undefined
									}
									data-sidebar-project-id={row.project.id}
									style={{ paddingLeft: row.depth * FOLDER_INDENT_PX }}
									className={cn(
										"rounded-md transition-shadow",
										row.project.id === highlightedProjectId &&
											"ring-2 ring-primary ring-inset",
									)}
								>
									<SortableProjectWrapper
										project={row.project}
										isCollapsed={isCollapsed}
										isDragDisabled={isProjectDragDisabled}
										workspaceShortcutLabels={workspaceShortcutLabels}
										onWorkspaceHover={refreshWorkspacePullRequest}
										onToggleCollapse={toggleProjectCollapsedOrDismiss}
									/>
								</div>
							),
						)}
					</SortableContext>
				</ProjectFoldersContext.Provider>
			)}
			<NewProjectFolderDialog
				open={newFolderParent !== null}
				onOpenChange={(open) => {
					if (!open) setNewFolderParent(null);
				}}
				parentPath={newFolderParent ?? ""}
				onCreate={(name) =>
					newFolderParent
						? projectFolders.createFolder(newFolderParent, name)
						: Promise.resolve(false)
				}
			/>
			{!isCollapsed && !workspacesListCollapsed && (
				<DashboardSidebarHiddenProjects
					projects={hiddenProjects}
					onShow={showHiddenProject}
				/>
			)}
			{!isCollapsed && isFilterActive && displayedGroups.length === 0 && (
				<div className="select-text cursor-text px-4 py-2 text-xs text-muted-foreground">
					{trimmedFilterQuery !== ""
						? t({
								message: `No projects match "${trimmedFilterQuery}"`,
							})
						: t({ message: "No local workspaces" })}
				</div>
			)}
		</>
	);
	const cardSlot = (
		<SidebarCardSlot
			isCollapsed={isCollapsed}
			entries={[
				isPreviewingReleaseNotes ? releaseNotesCard : null,
				paymentFailedCard,
				setupScriptCard,
				gettingStartedCard,
				releaseNotesCard,
			]}
		/>
	);

	return (
		<DashboardSidebarSelectionProvider
			availableWorkspaceIds={selectableWorkspaceIds}
			activeWorkspaceId={activeV2WorkspaceId}
		>
			<DashboardSidebarBulkDeleteMount />
			<DashboardSidebarSectionRenameProvider>
				<DashboardSidebarHoverProvider>
					<DashboardSidebarWorkspaceStatusProvider
						workspaces={statusWorkspaces}
						activeWorkspaceId={activeV2WorkspaceId}
					>
						{/* Port data comes from the single DashboardSidebarPortsProvider in the
						    dashboard layout, which wraps this sidebar. */}
						<DashboardSidebarHoverCardOverlay>
							<DashboardSidebarDndProvider
								projects={displayedGroups}
								pinnedWorkspaces={pinnedWorkspaces}
								sessionChildren={sessionChildren}
								isSidebarCollapsed={isCollapsed}
								workspaceShortcutLabels={workspaceShortcutLabels}
								onReorderProjects={handleReorderProjects}
								isProjectDragDisabled={isProjectDragDisabled}
								isChildDragDisabled={isChildDragDisabled}
							>
								{isOrganonShell ? (
									!isCollapsed && (
										<div className="flex h-full flex-col">
											<DashboardSidebarShellHeader />
											<OverflowFadeContainer
												fadeEdges={["top", "bottom"]}
												className="flex-1 overflow-y-auto hide-scrollbar"
												{...folderSelectionHandlers}
											>
												<DashboardSidebarGithubNotice
													status={githubStatus}
													isCollapsed={isCollapsed}
												/>
												{workspaceList}
											</OverflowFadeContainer>
											{cardSlot}
										</div>
									)
								) : (
									<div className="flex h-full flex-col border-r border-border bg-sidebar dark:bg-muted/35">
										<DashboardSidebarHeader isCollapsed={isCollapsed} />

										<OverflowFadeContainer
											fadeEdges={["top", "bottom"]}
											className="min-h-0 flex-1 overflow-y-auto hide-scrollbar"
											{...folderSelectionHandlers}
										>
											<DashboardSidebarGithubNotice
												status={githubStatus}
												isCollapsed={isCollapsed}
											/>
											{workspaceList}
										</OverflowFadeContainer>
										{cardSlot}
										<div
											className={cn(
												"flex shrink-0 flex-col gap-2 border-t border-border bg-muted/30 py-2",
												isCollapsed ? "items-center" : "px-3",
											)}
										>
											{!isCollapsed && <QuotaRings hoverCardSide="top" />}
											{!isCollapsed && <SidebarSystemUsage />}
											<div
												ref={footerRef}
												className={cn(
													isCollapsed
														? "flex flex-col items-center gap-2"
														: "flex items-center gap-1",
												)}
											>
												{isCollapsed && <QuotaRings hoverCardSide="right" />}
												{isCollapsed ? (
													<OrganizationDropdown variant="collapsed" />
												) : (
													<div className="min-w-0 flex-1">
														<OrganizationDropdown variant="expanded" />
													</div>
												)}

												<UpdatesPill isCollapsed={isCollapsed} />
												<Tooltip delayDuration={300}>
													<TooltipTrigger asChild>
														<button
															type="button"
															aria-label={t({
																message: "Settings",
															})}
															onClick={() =>
																navigate({ to: "/settings/account" })
															}
															className={cn(
																"flex size-8 shrink-0 items-center justify-center rounded-md transition-colors",
																isSettingsOpen
																	? "bg-fill-selected text-muted-foreground"
																	: "text-muted-foreground hover:bg-fill-hover",
															)}
														>
															<HiOutlineCog6Tooth className="size-3.5" />
														</button>
													</TooltipTrigger>
													<TooltipContent side={isCollapsed ? "right" : "top"}>
														{settingsHotkey !== "Unassigned"
															? t({
																	message: `Settings (${settingsHotkey})`,
																})
															: t({
																	message: "Settings",
																})}
													</TooltipContent>
												</Tooltip>
											</div>
										</div>
									</div>
								)}
							</DashboardSidebarDndProvider>
						</DashboardSidebarHoverCardOverlay>
					</DashboardSidebarWorkspaceStatusProvider>
				</DashboardSidebarHoverProvider>
			</DashboardSidebarSectionRenameProvider>
		</DashboardSidebarSelectionProvider>
	);
});

export const DashboardSidebar = memo(function DashboardSidebar(
	props: DashboardSidebarProps,
) {
	return (
		<DashboardSidebarActionsProvider>
			<DashboardSidebarContent {...props} />
		</DashboardSidebarActionsProvider>
	);
});
