import { toast } from "@organon/ui/sonner";
import { useCallback, useMemo } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type { ProjectFolderSetting } from "../../utils/groupProjectsIntoFolders";

interface FolderSettingRow {
	folderKey: string;
	displayName: string | null;
	isCollapsed: boolean;
	createdInApp: boolean;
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
		createdInApp: existing?.createdInApp ?? false,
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
						createdInApp: row.createdInApp,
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

	const createdFolderKeys = useMemo(
		() =>
			(data?.settings ?? [])
				.filter((row) => row.createdInApp)
				.map((row) => row.folderKey),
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
	const createMutation = electronTrpc.projectFolders.create.useMutation({
		onSettled: refresh,
	});
	const removeMutation = electronTrpc.projectFolders.remove.useMutation({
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
			const madeHere = settings[folderKey]?.createdInApp === true;
			// A folder made here may be renamed on disk, which changes its key;
			// the refreshed list shows it, so only a display name is shown early.
			if (!madeHere) {
				utils.projectFolders.list.setData(undefined, (current) =>
					current
						? upsertSetting(current, folderKey, { displayName: name })
						: current,
				);
			}
			renameMutation.mutate(
				{ folderKey, displayName: name },
				{ onError: (error) => toast.error(error.message) },
			);
		},
		[utils, renameMutation, settings],
	);
	/** Makes a folder on disk; resolves false when it was refused. */
	const createFolder = useCallback(
		async (parentPath: string, name: string): Promise<boolean> => {
			try {
				await createMutation.mutateAsync({ parentPath, name });
				return true;
			} catch (error) {
				toast.error(error instanceof Error ? error.message : String(error));
				return false;
			}
		},
		[createMutation],
	);
	const deleteFolder = useCallback(
		(folderKey: string) => {
			removeMutation.mutate(
				{ folderKey },
				{ onError: (error) => toast.error(error.message) },
			);
		},
		[removeMutation],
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
		/** False until the folder list first loads. */
		isLoaded: data !== undefined,
		settings,
		assignments,
		createdFolderKeys,
		toggleFolderCollapsed,
		renameFolder,
		assignProject,
		createFolder,
		deleteFolder,
	};
}
