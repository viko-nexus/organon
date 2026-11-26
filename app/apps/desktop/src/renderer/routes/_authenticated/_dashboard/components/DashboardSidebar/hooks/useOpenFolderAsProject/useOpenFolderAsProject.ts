import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { toast } from "@organon/ui/sonner";
import { useNavigate } from "@tanstack/react-router";
import { useCallback, useRef } from "react";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { getBaseName } from "renderer/lib/pathBasename";
import {
	type ProjectSetupResult,
	useFinalizeProjectSetup,
} from "renderer/react-query/projects";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useFilesPaneIntent } from "renderer/stores/files-pane-intent";
import { useWorkspaceCreates } from "renderer/stores/workspace-creates";

/**
 * Turns an empty folder made with "New Folder" into a project and opens it
 * like a project folder (D-23, D-69): the folder is added as it is, without
 * git (phase 12, D-77), and its local workspace opens on its files with a
 * chat beside them.
 */
export function useOpenFolderAsProject(): (folderPath: string) => void {
	const { t } = useLingui();
	const navigate = useNavigate();
	const hostService = useLocalHostService();
	const { machineId, waitForHostReady } = hostService;
	const { submit } = useWorkspaceCreates();
	const finalizeSetup = useFinalizeProjectSetup();
	// One folder at a time: a second click while it is being set up is ignored.
	const busyRef = useRef(false);

	return useCallback(
		(folderPath: string) => {
			if (busyRef.current) return;
			busyRef.current = true;
			void (async () => {
				try {
					const hostUrl = await waitForHostReady();
					if (!hostUrl) {
						toast.error(
							getHostServiceUnavailableMessage(hostService, {
								action: "importFolder",
							}),
						);
						return;
					}
					let project: ProjectSetupResult;
					try {
						project = await getHostServiceClientByUrl(
							hostUrl,
						).project.create.mutate({
							name: getBaseName(folderPath),
							mode: { kind: "folder", path: folderPath },
						});
					} catch (err) {
						const reason = errorMessage(err);
						toast.error(
							t({ message: `Could not open the project folder: ${reason}` }),
						);
						return;
					}
					finalizeSetup(hostUrl, project);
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
		[
			finalizeSetup,
			hostService,
			machineId,
			navigate,
			submit,
			t,
			waitForHostReady,
		],
	);
}
