import { useLingui } from "@lingui/react/macro";
import { Link } from "@tanstack/react-router";
import { useMemo } from "react";
import { resolveProjectIconUrl } from "renderer/hooks/host-projects/resolveProjectIconUrl";
import { useHostProjects } from "renderer/hooks/host-projects/useHostProjects";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { getFileIcon } from "renderer/lib/fileIcons";
import { SidebarProjectIcon } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/components/SidebarProjectIcon";
import { useSidebarProjectList } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/hooks/useDashboardSidebarData";
import { useProjectFolders } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/hooks/useProjectFolders";
import { sidebarProjectSections } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/utils/sidebarProjectSections";
import {
	type SettingsListGroup,
	SettingsListSidebar,
	settingsListItemClass,
} from "../../../components/SettingsListSidebar";
import { RecentlyDeletedLink } from "./components/RecentlyDeletedLink";

interface ProjectRow {
	id: string;
	name: string;
	iconUrl: string | null;
	color: string | null;
}

const toRow = (project: {
	id: string;
	name: string;
	iconUrl?: string | null;
	color: string | null;
}): ProjectRow => ({
	id: project.id,
	name: project.name,
	iconUrl: project.iconUrl ?? null,
	color: project.color,
});

const folderBaseName = (folderKey: string) =>
	folderKey.slice(folderKey.lastIndexOf("/") + 1);

interface ProjectsSettingsSidebarProps {
	selectedProjectId: string | null;
}

export function ProjectsSettingsSidebar({
	selectedProjectId,
}: ProjectsSettingsSidebarProps) {
	const { t } = useLingui();

	// The sidebar's own list, folders and order (D-16, D-40), so both read
	// the same; hidden projects come last.
	const { sidebarProjects, hiddenProjects } = useSidebarProjectList();
	const { projects: hostProjects } = useHostProjects();
	const { assignments, settings } = useProjectFolders();
	const { preferences } = useV2UserPreferences();
	const sortMode = preferences.sidebarProjectSortMode;

	const listGroups = useMemo<Array<SettingsListGroup<ProjectRow>>>(() => {
		const placed = new Set([
			...sidebarProjects.map((project) => project.id),
			...hiddenProjects.map((project) => project.id),
		]);
		// A project with no sidebar row yet still needs its settings page.
		const unplaced = hostProjects
			.filter((project) => !placed.has(project.projectKey))
			.map((project) => ({
				id: project.projectKey,
				name: project.name,
				iconUrl: resolveProjectIconUrl(project) ?? null,
				color: project.color,
				repoPath: project.repoPath ?? null,
			}));
		const groups: Array<SettingsListGroup<ProjectRow>> = sidebarProjectSections(
			[...sidebarProjects, ...unplaced],
			{
				assignments,
				settings,
				sortMode,
			},
		).map((section) => ({
			id: section.key,
			title: section.folder ? section.path.join(" / ") : null,
			icon: section.folder ? (
				<img
					src={getFileIcon(folderBaseName(section.folder.key), true, true).src}
					alt=""
					className="size-4 shrink-0"
					draggable={false}
				/>
			) : undefined,
			rows: section.projects.map(toRow),
		}));
		if (hiddenProjects.length > 0) {
			groups.push({
				id: "hidden",
				title: t({ message: "Hidden" }),
				rows: hiddenProjects.map(toRow),
			});
		}
		return groups;
	}, [
		sidebarProjects,
		hiddenProjects,
		hostProjects,
		assignments,
		settings,
		sortMode,
		t,
	]);

	return (
		<SettingsListSidebar
			searchPlaceholder={t({
				message: "Filter projects...",
			})}
			searchAriaLabel={t({
				message: "Filter projects",
			})}
			hideFilterWhenEmpty
			groups={listGroups}
			listFooter={<RecentlyDeletedLink />}
			filterRow={(row, q) => row.name.toLowerCase().includes(q.toLowerCase())}
			getRowKey={(row) => row.id}
			emptyLabel={t({
				message: "No projects yet.",
			})}
			noMatchLabel={(q) =>
				t({
					message: `No projects match "${q}".`,
				})
			}
			renderRow={(row) => (
				<Link
					to="/settings/projects/$projectId"
					params={{ projectId: row.id }}
					className={settingsListItemClass(
						row.id === selectedProjectId,
						"gap-2",
					)}
				>
					<SidebarProjectIcon
						projectName={row.name}
						iconUrl={row.iconUrl}
						color={row.color}
						className="size-4 shrink-0"
					/>
					<span className="truncate">{row.name}</span>
				</Link>
			)}
		/>
	);
}
