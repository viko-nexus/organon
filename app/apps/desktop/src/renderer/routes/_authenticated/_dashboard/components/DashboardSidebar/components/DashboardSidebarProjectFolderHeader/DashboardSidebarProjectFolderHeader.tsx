import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { type ReactNode, useState } from "react";
import {
	LuFolderPlus,
	LuMessageSquare,
	LuPencil,
	LuTrash2,
} from "react-icons/lu";
import { getFileIcon } from "renderer/lib/fileIcons";
import { RenameInput } from "renderer/screens/main/components/WorkspaceSidebar/RenameInput";
import { DashboardSidebarGroupHeader } from "../DashboardSidebarGroupHeader";
import { rowClickExpands } from "./rowClickExpands";

const folderBaseName = (folderKey: string) =>
	folderKey.slice(folderKey.lastIndexOf("/") + 1);

interface DashboardSidebarProjectFolderHeaderProps {
	folderKey: string;
	label: string;
	/** The target folder for new projects, drawn selected. */
	isSelected?: boolean;
	/** A row click selects the folder, or clears it when already selected. */
	onSelect?: (folderKey: string) => void;
	isCollapsed: boolean;
	onToggleCollapse: (folderKey: string, isCollapsed: boolean) => void;
	onRename: (folderKey: string, displayName: string | null) => void;
	/** Opens this folder as a project with files and a chat (D-69). */
	onOpenWithChat?: (folderKey: string) => void;
	/** Opens "New Folder" to make a folder inside this one (D-67). */
	onNewFolder?: (folderKey: string) => void;
	/** Only a folder made with "New folder" can be deleted (D-67). */
	onDelete?: (folderKey: string) => void;
	/** Agent status of the projects inside, shown while collapsed. */
	status?: ReactNode;
}

/** A collapsible folder of projects, named after the folder on disk (D-16). */
export function DashboardSidebarProjectFolderHeader({
	folderKey,
	label,
	isSelected = false,
	onSelect,
	isCollapsed,
	onToggleCollapse,
	onRename,
	onNewFolder,
	onOpenWithChat,
	onDelete,
	status,
}: DashboardSidebarProjectFolderHeaderProps) {
	const { t } = useLingui();
	const [isRenaming, setIsRenaming] = useState(false);
	const [value, setValue] = useState(label);

	const startRename = () => {
		setValue(label);
		setIsRenaming(true);
	};

	return (
		<DashboardSidebarGroupHeader
			title={folderKey}
			indentation="top-level"
			// Folder names read at the weight of the project names beside them, and
			// sit in the project rows' columns (mx-2, pl-2).
			className={cn(
				"ml-2 text-foreground",
				isSelected && "bg-fill-selected hover:bg-fill-selected",
			)}
			aria-pressed={isSelected}
			data-selected={isSelected || undefined}
			glyph={
				<img
					src={getFileIcon(folderBaseName(folderKey), true, !isCollapsed).src}
					alt=""
					className="size-4 shrink-0"
					draggable={false}
				/>
			}
			isCollapsed={isCollapsed}
			isEditing={isRenaming}
			status={status}
			// The row selects (and opens) the folder, the chevron alone collapses it:
			// selecting must never hide the folder new projects go into.
			onToggleCollapse={() => {
				onSelect?.(folderKey);
				if (rowClickExpands({ isSelected, isCollapsed }))
					onToggleCollapse(folderKey, false);
			}}
			chevron={{
				label: isCollapsed
					? t({ message: "Expand" })
					: t({ message: "Collapse" }),
				onToggle: () => onToggleCollapse(folderKey, !isCollapsed),
			}}
			label={
				isRenaming ? (
					<RenameInput
						value={value}
						onChange={setValue}
						onSubmit={() => {
							onRename(folderKey, value.trim() || null);
							setIsRenaming(false);
						}}
						onCancel={() => setIsRenaming(false)}
						className="-ml-1 h-5 w-full min-w-0 border-none bg-transparent px-1 py-0 text-[13px] font-medium text-foreground outline-none"
					/>
				) : (
					<span className="truncate">{label}</span>
				)
			}
			actions={
				isRenaming ? null : (
					<>
						{onOpenWithChat ? (
							<button
								type="button"
								aria-label={t({ message: "Open Chat" })}
								title={t({ message: "Open Chat" })}
								className="grid size-5 place-items-center rounded opacity-0 transition-opacity hover:bg-fill-hover group-hover:opacity-100"
								onClick={(event) => {
									event.stopPropagation();
									onOpenWithChat(folderKey);
								}}
							>
								<LuMessageSquare className="size-3" />
							</button>
						) : null}
						{onNewFolder ? (
							<button
								type="button"
								aria-label={t({ message: "New Folder" })}
								title={t({ message: "New Folder" })}
								className="grid size-5 place-items-center rounded opacity-0 transition-opacity hover:bg-fill-hover group-hover:opacity-100"
								onClick={(event) => {
									event.stopPropagation();
									onNewFolder(folderKey);
								}}
							>
								<LuFolderPlus className="size-3" />
							</button>
						) : null}
						<button
							type="button"
							aria-label={t({ message: "Rename folder" })}
							title={t({ message: "Rename folder" })}
							className="grid size-5 place-items-center rounded opacity-0 transition-opacity hover:bg-fill-hover group-hover:opacity-100"
							onClick={(event) => {
								event.stopPropagation();
								startRename();
							}}
						>
							<LuPencil className="size-3" />
						</button>
						{onDelete ? (
							<button
								type="button"
								aria-label={t({ message: "Delete" })}
								title={t({ message: "Delete" })}
								className="grid size-5 place-items-center rounded opacity-0 transition-opacity hover:bg-fill-hover group-hover:opacity-100"
								onClick={(event) => {
									event.stopPropagation();
									onDelete(folderKey);
								}}
							>
								<LuTrash2 className="size-3" />
							</button>
						) : null}
					</>
				)
			}
		/>
	);
}
