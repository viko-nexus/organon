import { LuFolder } from "react-icons/lu";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";
import type { DashboardSidebarProject } from "../../../../types";
import type { ProjectFolder } from "../../../../utils/groupProjectsIntoFolders";
import { getProjectChildrenWorkspaces } from "../../../../utils/projectChildren";
import { DashboardSidebarWorkspaceItem } from "../../../DashboardSidebarWorkspaceItem";

/** A folder's subfolders, projects and workspaces, shown from the icon rail. */
export function DashboardSidebarFolderFlyout({
	folder,
	workspaceShortcutLabels,
	onWorkspaceHover,
}: {
	folder: ProjectFolder<DashboardSidebarProject>;
	workspaceShortcutLabels: Map<string, string>;
	onWorkspaceHover: (workspaceId: string) => void | Promise<void>;
}) {
	return (
		<div className="flex flex-col">
			{folder.folders.map((child) => (
				<div key={child.key} className="flex flex-col">
					<div
						title={child.key}
						className="flex items-center gap-1.5 px-2 pt-2 pb-1 text-[12px] font-medium text-muted-foreground"
					>
						<LuFolder className="size-3.5 shrink-0" />
						<span className="truncate">{child.label}</span>
					</div>
					<div className="pl-3">
						<DashboardSidebarFolderFlyout
							folder={child}
							workspaceShortcutLabels={workspaceShortcutLabels}
							onWorkspaceHover={onWorkspaceHover}
						/>
					</div>
				</div>
			))}
			{folder.projects.map((project) => (
				<div key={project.id} className="flex flex-col">
					<div className="flex items-center gap-2 px-2 pt-2 pb-1 text-[12px] font-medium text-foreground">
						<ProjectThumbnail
							projectName={project.name}
							iconUrl={project.iconUrl}
							color={project.color}
							className="size-4 text-[10px]"
						/>
						<span className="truncate">{project.name}</span>
					</div>
					{getProjectChildrenWorkspaces(project.children).map((workspace) => (
						<DashboardSidebarWorkspaceItem
							key={workspace.id}
							workspace={workspace}
							onHoverCardOpen={onWorkspaceHover}
							shortcutLabel={workspaceShortcutLabels.get(workspace.id)}
						/>
					))}
				</div>
			))}
		</div>
	);
}
