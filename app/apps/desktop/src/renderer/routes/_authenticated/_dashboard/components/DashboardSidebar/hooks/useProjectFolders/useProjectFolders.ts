import { useCallback, useMemo } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type { ProjectFolderSetting } from "../../utils/groupProjectsIntoFolders";

interface FolderSettingRow {
	folderKey: string;
	displayName: string | null;
	isCollapsed: boolean;
	updatedAt: number;
}

interface FolderAssignmentRow {
	projectId: string;
	folderKey: string;
	updatedAt: number;
}

interface FolderListData {
	settings: FolderSettingRow[];
	assignments: FolderAssignmentRow[];
}

function upsertSetting<T extends FolderListData>(
	current: T,
	folderKey: string,
	change: Partial<Pick<FolderSettingRow, "displayName" | "isCollapsed">>,
): T {
	const existing = current.settings.find((row) => row.folderKey === folderKey);
	const row: FolderSettingRow = {
		folderKey,
		displayName: existing?.displayName ?? null,
		isCollapsed: existing?.isCollapsed ?? false,
		updatedAt: Date.now(),
		...change,
	};
	return {
		...current,
		settings: [
			...current.settings.filter((s) => s.folderKey !== folderKey),
			row,
		],
	};
}

function assignInList<T extends FolderListData>(
	current: T,
	projectId: string,
	folderKey: string | null,
): T {
	return {
		...current,
		assignments: [
			...current.assignments.filter((a) => a.projectId !== projectId),
			...(folderKey ? [{ projectId, folderKey, updatedAt: Date.now() }] : []),
		],
	};
}

/** Folder names, collapse state and hand-made moves, from local SQLite (D-16). */
export function useProjectFolders() {
	const utils = electronTrpc.useUtils();
	const { data } = electronTrpc.projectFolders.list.useQuery();

	const settings = useMemo<Record<string, ProjectFolderSetting>>(
		() =>
			Object.fromEntries(
				(data?.settings ?? []).map((row) => [
					row.folderKey,
					{
						folderKey: row.folderKey,
						displayName: row.displayName,
						isCollapsed: row.isCollapsed,
					},
				]),
			),
		[data],
	);
	const assignments = useMemo<Record<string, string>>(
		() =>
			Object.fromEntries(
				(data?.assignments ?? []).map((row) => [row.projectId, row.folderKey]),
			),
		[data],
	);

	const refresh = useCallback(
		() => utils.projectFolders.list.invalidate(),
		[utils],
	);
	const setCollapsedMutation =
		electronTrpc.projectFolders.setCollapsed.useMutation({
			onSettled: refresh,
		});
	const renameMutation = electronTrpc.projectFolders.rename.useMutation({
		onSettled: refresh,
	});
	const assignMutation = electronTrpc.projectFolders.assign.useMutation({
		onSettled: refresh,
	});

	const toggleFolderCollapsed = useCallback(
		(folderKey: string, isCollapsed: boolean) => {
			utils.projectFolders.list.setData(undefined, (current) =>
				current ? upsertSetting(current, folderKey, { isCollapsed }) : current,
			);
			setCollapsedMutation.mutate({ folderKey, isCollapsed });
		},
		[utils, setCollapsedMutation],
	);
	const renameFolder = useCallback(
		(folderKey: string, displayName: string | null) => {
			const name = displayName?.trim() || null;
			utils.projectFolders.list.setData(undefined, (current) =>
				current
					? upsertSetting(current, folderKey, { displayName: name })
					: current,
			);
			renameMutation.mutate({ folderKey, displayName: name });
		},
		[utils, renameMutation],
	);
	const assignProject = useCallback(
		(projectId: string, folderKey: string | null) => {
			utils.projectFolders.list.setData(undefined, (current) =>
				current ? assignInList(current, projectId, folderKey) : current,
			);
			assignMutation.mutate({ projectId, folderKey });
		},
		[utils, assignMutation],
	);

	return {
		settings,
		assignments,
		toggleFolderCollapsed,
		renameFolder,
		assignProject,
	};
}
