import { getProjectFolderIcon } from "renderer/lib/fileIcons";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";

const isGithubAvatar = (url: string) => url.startsWith("https://github.com/");

interface SidebarProjectIconProps {
	projectName: string;
	iconUrl: string | null | undefined;
	color: string | null;
	/** Draws the folder open, as for a project showing its workspaces. */
	isOpen?: boolean;
	className?: string;
}

/**
 * A project's icon as the sidebar draws it: a folder, as VS Code draws a
 * workspace root (D-72), unless the project has a custom icon.
 */
export function SidebarProjectIcon({
	projectName,
	iconUrl,
	color,
	isOpen = false,
	className,
}: SidebarProjectIconProps) {
	return iconUrl && !isGithubAvatar(iconUrl) ? (
		<ProjectThumbnail
			projectName={projectName}
			iconUrl={iconUrl}
			color={color}
			className={className}
		/>
	) : (
		<img
			src={getProjectFolderIcon(isOpen).src}
			alt=""
			className={className}
			draggable={false}
		/>
	);
}
