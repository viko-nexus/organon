import { createPortal } from "react-dom";
import { LuGitBranch } from "react-icons/lu";
import { useHostProjects } from "renderer/hooks/host-projects/useHostProjects";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";
import { useWorkspace } from "../../../providers/WorkspaceProvider";
import { workspaceTitleParts } from "./utils/workspaceTitleParts";

/**
 * "Project › Workspace · branch" at the start of the title bar, so an open
 * workspace says which one it is (D-68). Outside the shell, where there is no
 * title bar slot, it renders nothing.
 */
export function WorkspaceTitleLabel({
	slot,
}: {
	slot: HTMLElement | null | undefined;
}) {
	const { workspace } = useWorkspace();
	const { projects } = useHostProjects();
	if (!slot) return null;
	const project = workspace.projectId
		? projects.find((item) => item.id === workspace.projectId)
		: undefined;
	const parts = workspaceTitleParts({
		projectName: project?.name,
		workspaceName: workspace.name,
		branch: workspace.branch,
	});
	const title = [parts.project, parts.workspace].filter(Boolean).join(" › ");

	return createPortal(
		<div
			// First in the slot, before the tab bar the workspace portals there.
			className="order-first flex min-w-0 max-w-[45%] shrink items-center gap-1.5 pr-3 pl-3 text-xs text-muted-foreground"
			title={parts.branch ? `${title} · ${parts.branch}` : title}
		>
			{project ? (
				<ProjectThumbnail
					projectName={project.name}
					iconUrl={project.icon}
					color={project.color}
					className="size-4 shrink-0 text-[10px]"
				/>
			) : null}
			{parts.project ? (
				<>
					<span className="truncate">{parts.project}</span>
					<span className="shrink-0 opacity-60">›</span>
				</>
			) : null}
			<span className="truncate font-medium text-foreground">
				{parts.workspace}
			</span>
			{parts.branch ? (
				<span className="flex min-w-0 shrink items-center gap-1 opacity-80">
					<LuGitBranch className="size-3 shrink-0" />
					<span className="truncate font-mono">{parts.branch}</span>
				</span>
			) : null}
		</div>,
		slot,
	);
}
