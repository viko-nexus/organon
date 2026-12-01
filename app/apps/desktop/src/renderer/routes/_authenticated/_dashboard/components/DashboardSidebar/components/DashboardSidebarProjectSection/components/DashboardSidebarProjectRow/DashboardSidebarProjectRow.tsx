import { Trans, useLingui } from "@lingui/react/macro";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import {
	type ComponentPropsWithoutRef,
	forwardRef,
	type ReactNode,
} from "react";
import { HiChevronRight, HiMiniPlus } from "react-icons/hi2";
import { getProjectFolderIcon } from "renderer/lib/fileIcons";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";
import { RenameInput } from "renderer/screens/main/components/WorkspaceSidebar/RenameInput";

/** The avatar shown when a project has no icon of its own. */
const isGithubAvatar = (url: string) => url.startsWith("https://github.com/");

interface DashboardSidebarProjectRowProps
	extends ComponentPropsWithoutRef<"div"> {
	projectName: string;
	iconUrl: string | null;
	projectColor: string | null;
	isCollapsed: boolean;
	isRenaming: boolean;
	renameValue: string;
	onRenameValueChange: (value: string) => void;
	onSubmitRename: () => void;
	onCancelRename: () => void;
	/** Absent when the name is not the user's to change. */
	onStartRename?: () => void;
	onToggleCollapse: () => void;
	/** Opens the project folder; false when the project has none here, and
	 * the row then toggles its workspace list instead. */
	onOpenFolder?: () => boolean;
	onNewWorkspace: () => void;
	/** Shown in the + button's place until hover, e.g. agent status. */
	status?: ReactNode;
}

export const DashboardSidebarProjectRow = forwardRef<
	HTMLDivElement,
	DashboardSidebarProjectRowProps
>(
	(
		{
			projectName,
			iconUrl,
			projectColor,
			isCollapsed,
			isRenaming,
			renameValue,
			onRenameValueChange,
			onSubmitRename,
			onCancelRename,
			onStartRename,
			onToggleCollapse,
			onOpenFolder,
			onNewWorkspace,
			status,
			className,
			...props
		},
		ref,
	) => {
		const { t } = useLingui();
		const activate = () => {
			if (!onOpenFolder?.()) onToggleCollapse();
		};
		return (
			// biome-ignore lint/a11y/noStaticElementInteractions: The header acts as a single toggle target in view mode while preserving nested inline controls.
			<div
				ref={ref}
				role={isRenaming ? undefined : "button"}
				tabIndex={isRenaming ? undefined : 0}
				onClick={isRenaming ? undefined : activate}
				onDoubleClick={isRenaming ? undefined : onStartRename}
				onKeyDown={
					isRenaming
						? undefined
						: (event) => {
								if (event.key === "Enter" || event.key === " ") {
									event.preventDefault();
									activate();
								}
							}
				}
				className={cn(
					"group mx-2 flex h-7 items-center rounded-md pl-2 pr-1 text-[13px] font-medium",
					"hover:bg-fill-hover transition-colors",
					className,
				)}
				{...props}
			>
				<div className="flex min-w-0 flex-1 items-center gap-2">
					<button
						type="button"
						tabIndex={isRenaming ? -1 : 0}
						onClick={(event) => {
							event.stopPropagation();
							onToggleCollapse();
						}}
						onKeyDown={(event) => event.stopPropagation()}
						onDoubleClick={(event) => event.stopPropagation()}
						aria-expanded={!isCollapsed}
						aria-label={
							isCollapsed
								? t({ message: `Show workspaces of ${projectName}` })
								: t({ message: `Hide workspaces of ${projectName}` })
						}
						className="flex size-4 shrink-0 items-center justify-center rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
					>
						{iconUrl && !isGithubAvatar(iconUrl) ? (
							<ProjectThumbnail
								projectName={projectName}
								iconUrl={iconUrl}
								color={projectColor}
								className="size-4 group-hover:hidden"
							/>
						) : (
							// A project is a folder, drawn as VS Code draws a
							// workspace root (D-72); a custom icon still wins.
							<img
								src={getProjectFolderIcon(!isCollapsed).src}
								alt=""
								className="size-4 group-hover:hidden"
								draggable={false}
							/>
						)}
						<HiChevronRight
							className={cn(
								"hidden size-4 text-muted-foreground transition-transform group-hover:block",
								!isCollapsed && "rotate-90",
							)}
						/>
					</button>
					{isRenaming ? (
						<RenameInput
							value={renameValue}
							onChange={onRenameValueChange}
							onSubmit={onSubmitRename}
							onCancel={onCancelRename}
							className="-ml-1 h-6 min-w-0 flex-1 bg-transparent border-none px-1 py-0 text-sm font-medium outline-none"
						/>
					) : (
						<span className="truncate">{projectName}</span>
					)}
				</div>

				{!isRenaming && (
					<div className="ml-1 flex size-6 shrink-0 items-center justify-center">
						{status ? (
							<span className="flex group-hover:hidden group-has-[:focus-visible]:hidden">
								{status}
							</span>
						) : null}
						<Tooltip delayDuration={500}>
							<TooltipTrigger asChild>
								<button
									type="button"
									onClick={(event) => {
										event.stopPropagation();
										onNewWorkspace();
									}}
									onKeyDown={(event) => event.stopPropagation()}
									onContextMenu={(event) => event.stopPropagation()}
									aria-label={t({
										message: "New workspace",
									})}
									className="hidden size-full items-center justify-center rounded transition-colors hover:bg-fill-hover group-hover:flex group-has-[:focus-visible]:flex focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
								>
									<HiMiniPlus className="size-4 text-muted-foreground" />
								</button>
							</TooltipTrigger>
							<TooltipContent side="bottom">
								<Trans>New workspace</Trans>
							</TooltipContent>
						</Tooltip>
					</div>
				)}
			</div>
		);
	},
);
