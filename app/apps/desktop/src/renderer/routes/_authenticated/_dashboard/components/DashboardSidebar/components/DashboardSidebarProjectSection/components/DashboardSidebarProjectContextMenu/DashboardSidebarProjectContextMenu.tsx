import { Trans } from "@lingui/react/macro";
import {
	ContextMenu,
	ContextMenuContent,
	ContextMenuItem,
	ContextMenuSeparator,
	ContextMenuSub,
	ContextMenuSubContent,
	ContextMenuSubTrigger,
	ContextMenuTrigger,
} from "@organon/ui/context-menu";
import {
	LuEye,
	LuEyeOff,
	LuFolderInput,
	LuFolderOpen,
	LuFolderPlus,
	LuFolderTree,
	LuPencil,
	LuSettings,
	LuTrash2,
} from "react-icons/lu";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { useProjectFoldersMenu } from "../../../../hooks/useProjectFolders";
import type { DashboardSidebarProject } from "../../../../types";
import { TOP_LEVEL_FOLDER_KEY } from "../../../../utils/groupProjectsIntoFolders";

interface DashboardSidebarProjectContextMenuProps {
	projectId: string;
	/** A `cloud-repo` stand-in has no checkout, settings or name of its own. */
	kind?: DashboardSidebarProject["kind"];
	onCreateSection: () => void;
	onImportWorktrees: () => void;
	onOpenInFinder: () => void;
	onOpenSettings: () => void;
	onHide: () => void;
	/** Null when the user cannot delete (not an organization owner). */
	onDelete: (() => void) | null;
	onRename: () => void;
	children: React.ReactNode;
}

export function DashboardSidebarProjectContextMenu({
	projectId,
	kind,
	onCreateSection,
	onImportWorktrees,
	onOpenInFinder,
	onOpenSettings,
	onHide,
	onDelete,
	onRename,
	children,
}: DashboardSidebarProjectContextMenuProps) {
	const { preferences, setTagFolderHidden } = useV2UserPreferences();
	const hiddenTags = preferences.hiddenTagFolders[projectId] ?? [];
	const hasCheckout = kind !== "cloud-repo";
	const foldersMenu = useProjectFoldersMenu();
	const currentFolderKey = foldersMenu?.folderKeyOf(projectId) ?? null;
	const otherFolders =
		foldersMenu?.folders.filter((folder) => folder.key !== currentFolderKey) ??
		[];
	const isMovedByHand = foldersMenu?.isMovedByHand(projectId) ?? false;
	// In a folder now, by its disk folder or a move: it can go beside the folders.
	const canMoveToTopLevel = currentFolderKey !== null;
	return (
		<ContextMenu>
			<ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
			<ContextMenuContent onCloseAutoFocus={(event) => event.preventDefault()}>
				{hasCheckout && (
					<>
						<ContextMenuItem onSelect={onRename}>
							<LuPencil className="size-4 mr-2" />
							<Trans>Rename</Trans>
						</ContextMenuItem>
						<ContextMenuSeparator />
						<ContextMenuItem onSelect={onOpenInFinder}>
							<LuFolderOpen className="size-4 mr-2" />
							<Trans>Open in Finder</Trans>
						</ContextMenuItem>
						<ContextMenuItem onSelect={onOpenSettings}>
							<LuSettings className="size-4 mr-2" />
							<Trans>Project Settings</Trans>
						</ContextMenuItem>
						<ContextMenuItem onSelect={onCreateSection}>
							<LuFolderPlus className="size-4 mr-2" />
							<Trans>New group</Trans>
						</ContextMenuItem>
						{hiddenTags.length > 0 ? (
							<ContextMenuSub>
								<ContextMenuSubTrigger>
									<LuEye className="size-4 mr-2" />
									<Trans>Hidden folders</Trans>
								</ContextMenuSubTrigger>
								<ContextMenuSubContent className="w-48 max-h-80 overflow-y-auto">
									{hiddenTags.map((tag) => (
										<ContextMenuItem
											key={tag}
											onSelect={() => setTagFolderHidden(projectId, tag, false)}
										>
											{tag}
										</ContextMenuItem>
									))}
								</ContextMenuSubContent>
							</ContextMenuSub>
						) : null}
						<ContextMenuItem onSelect={onImportWorktrees}>
							<LuFolderInput className="size-4 mr-2" />
							<Trans>Import untracked worktrees</Trans>
						</ContextMenuItem>
						{foldersMenu &&
						(otherFolders.length > 0 || isMovedByHand || canMoveToTopLevel) ? (
							<ContextMenuSub>
								<ContextMenuSubTrigger>
									<LuFolderTree className="size-4 mr-2" />
									<Trans>Move to folder</Trans>
								</ContextMenuSubTrigger>
								<ContextMenuSubContent className="w-56 max-h-80 overflow-y-auto">
									{otherFolders.map((folder) => (
										<ContextMenuItem
											key={folder.key}
											title={folder.key}
											onSelect={() =>
												foldersMenu.assignProject(projectId, folder.key)
											}
										>
											<span className="truncate">{folder.label}</span>
										</ContextMenuItem>
									))}
									{canMoveToTopLevel ? (
										<>
											{otherFolders.length > 0 ? (
												<ContextMenuSeparator />
											) : null}
											<ContextMenuItem
												onSelect={() =>
													foldersMenu.assignProject(
														projectId,
														TOP_LEVEL_FOLDER_KEY,
													)
												}
											>
												<Trans>Top level</Trans>
											</ContextMenuItem>
										</>
									) : null}
									{isMovedByHand ? (
										<>
											{otherFolders.length > 0 || canMoveToTopLevel ? (
												<ContextMenuSeparator />
											) : null}
											<ContextMenuItem
												onSelect={() =>
													foldersMenu.assignProject(projectId, null)
												}
											>
												<Trans>Back to its repository's folder</Trans>
											</ContextMenuItem>
										</>
									) : null}
								</ContextMenuSubContent>
							</ContextMenuSub>
						) : null}
						<ContextMenuSeparator />
					</>
				)}
				<ContextMenuItem onSelect={onHide}>
					<LuEyeOff className="size-4 mr-2" />
					<Trans>Hide from Sidebar</Trans>
				</ContextMenuItem>
				{onDelete ? (
					<ContextMenuItem variant="destructive" onSelect={onDelete}>
						<LuTrash2 className="size-4 mr-2" />
						<Trans>Delete Project…</Trans>
					</ContextMenuItem>
				) : null}
			</ContextMenuContent>
		</ContextMenu>
	);
}
