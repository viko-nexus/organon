import {
	HoverCard,
	HoverCardContent,
	HoverCardTrigger,
} from "@organon/ui/hover-card";
import { useMemo } from "react";
import { StatusIndicator } from "renderer/screens/main/components/StatusIndicator";
import { getHighestPriorityStatus } from "shared/tabs-types";
import { useSidebarWorkspaceStatuses } from "../../providers/DashboardSidebarWorkspaceStatusProvider";
import type { DashboardSidebarProject } from "../../types";
import {
	type ProjectFolder,
	projectsInFolderTree,
} from "../../utils/groupProjectsIntoFolders";
import { getProjectChildrenWorkspaces } from "../../utils/projectChildren";
import { DashboardSidebarFolderFlyout } from "./components/DashboardSidebarFolderFlyout";
import { folderBadge } from "./utils/folderBadge";

/** A top-level folder in the icon rail; hovering shows what it holds. */
export function DashboardSidebarCollapsedFolder({
	folder,
	workspaceShortcutLabels,
	onWorkspaceHover,
}: {
	folder: ProjectFolder<DashboardSidebarProject>;
	workspaceShortcutLabels: Map<string, string>;
	onWorkspaceHover: (workspaceId: string) => void | Promise<void>;
}) {
	const statuses = useSidebarWorkspaceStatuses();
	const workspaceIds = useMemo(
		() =>
			projectsInFolderTree(folder).flatMap((project) =>
				getProjectChildrenWorkspaces(project.children).map(
					(workspace) => workspace.id,
				),
			),
		[folder],
	);
	const status = getHighestPriorityStatus(
		workspaceIds.map((id) => statuses.get(id)?.status ?? undefined),
	);
	const { initials, hue } = folderBadge(folder.label, folder.key);

	return (
		<div className="flex flex-col items-center py-1">
			<HoverCard openDelay={150} closeDelay={250}>
				<HoverCardTrigger asChild>
					<button
						type="button"
						aria-label={folder.label}
						className="relative flex size-8 items-center justify-center rounded-md transition-colors hover:bg-fill-hover"
					>
						<span
							aria-hidden="true"
							style={{ backgroundColor: `hsl(${hue} 45% 42%)` }}
							className="flex size-5 items-center justify-center rounded text-[9px] font-semibold text-white"
						>
							{initials}
						</span>
						{status && (
							<StatusIndicator
								status={status}
								className="absolute top-1 right-1"
							/>
						)}
					</button>
				</HoverCardTrigger>
				<HoverCardContent
					side="right"
					align="start"
					className="max-h-[70vh] w-72 overflow-y-auto p-1"
				>
					<div
						title={folder.key}
						className="truncate px-2 pt-1 pb-1 text-[13px] font-semibold"
					>
						{folder.label}
					</div>
					<DashboardSidebarFolderFlyout
						folder={folder}
						workspaceShortcutLabels={workspaceShortcutLabels}
						onWorkspaceHover={onWorkspaceHover}
					/>
				</HoverCardContent>
			</HoverCard>
		</div>
	);
}
