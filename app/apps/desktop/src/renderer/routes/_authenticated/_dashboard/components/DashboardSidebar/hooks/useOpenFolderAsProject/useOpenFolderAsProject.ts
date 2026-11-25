import { useLingui } from "@lingui/react/macro";
import { toast } from "@organon/ui/sonner";
import { useNavigate } from "@tanstack/react-router";
import { useCallback, useRef } from "react";
import { useFolderFirstImport } from "renderer/routes/_authenticated/_dashboard/components/AddRepositoryModals/hooks/useFolderFirstImport";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useFilesPaneIntent } from "renderer/stores/files-pane-intent";
import { useWorkspaceCreates } from "renderer/stores/workspace-creates";

/**
 * Turns an empty folder made with "New Folder" into a project and opens it
 * like a project folder (D-23, D-69): the import asks to initialise git (an
 * empty first commit), then the project's local workspace opens on its files
 * with a chat beside them.
 */
export function useOpenFolderAsProject(): (folderPath: string) => void {
	const { t } = useLingui();
	const navigate = useNavigate();
	const { machineId } = useLocalHostService();
	const { submit } = useWorkspaceCreates();
	const folderImport = useFolderFirstImport({
		onError: (message) => toast.error(message),
	});
	// One folder at a time: a second click while it is being set up is ignored.
	const busyRef = useRef(false);

	return useCallback(
		(folderPath: string) => {
			if (busyRef.current) return;
			busyRef.current = true;
			void (async () => {
				try {
					const project = await folderImport.start(folderPath);
					if (!project) return;
					const workspaceId = crypto.randomUUID();
					const { completed } = submit({
						hostId: machineId,
						snapshot: {
							id: workspaceId,
							projectId: project.projectId,
							checkout: "local",
						},
					});
					useFilesPaneIntent
						.getState()
						.request(workspaceId, { openChat: true });
					void navigate({
						to: "/v2-workspace/$workspaceId",
						params: { workspaceId },
					});
					const outcome = await completed;
					if (!outcome.ok) {
						// Named `reason` so it reuses the translated project-folder message.
						const reason = outcome.error;
						toast.error(
							t({ message: `Could not open the project folder: ${reason}` }),
						);
						return;
					}
					// The host can resolve the create to another id; follow it.
					if (outcome.workspaceId !== workspaceId) {
						useFilesPaneIntent
							.getState()
							.retarget(workspaceId, outcome.workspaceId);
						void navigate({
							to: "/v2-workspace/$workspaceId",
							params: { workspaceId: outcome.workspaceId },
							replace: true,
						});
					}
				} finally {
					busyRef.current = false;
				}
			})();
		},
		[folderImport, machineId, navigate, submit, t],
	);
}
