import { useNavigate } from "@tanstack/react-router";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { navigateToV2Workspace } from "renderer/routes/_authenticated/_dashboard/utils/workspace-navigation";
import type { DashboardSidebarPort } from "../useDashboardSidebarPortsData";

type OpenablePort = Pick<
	DashboardSidebarPort,
	"port" | "hostType" | "workspaceId" | "terminalId"
>;

/** Where this machine reaches the port, or null for a port on another machine. */
export function getPortBrowserUrl(
	port: Pick<DashboardSidebarPort, "port" | "hostType">,
): string | null {
	if (port.hostType !== "local-device") return null;
	return `http://localhost:${port.port}`;
}

/**
 * Opens a port the way a plain click does: in the browser configured under
 * Settings → Links → Ports, or, for a remote port, by jumping to the
 * terminal that serves it.
 */
export function usePortOpener() {
	const navigate = useNavigate();
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const { preferences } = useV2UserPreferences();

	const openExternal = (url: string) => {
		if (!openUrl.isPending) openUrl.mutate(url);
	};

	const openPort = (port: OpenablePort) => {
		const url = getPortBrowserUrl(port);
		if (url === null) {
			void navigateToV2Workspace(port.workspaceId, navigate, {
				search: {
					terminalId: port.terminalId,
					focusRequestId: crypto.randomUUID(),
				},
			});
			return;
		}
		if (preferences.portOpenAction === "external") {
			openExternal(url);
			return;
		}
		void navigateToV2Workspace(port.workspaceId, navigate, {
			search: {
				openUrl: url,
				openUrlTarget:
					preferences.portOpenAction === "newTab" ? "new-tab" : "current-tab",
				openUrlRequestId: crypto.randomUUID(),
			},
		});
	};

	return { openPort, openExternal };
}

export function usePortOpenActions(port: DashboardSidebarPort) {
	const { openPort, openExternal } = usePortOpener();
	const browserUrl = getPortBrowserUrl(port);

	return {
		canOpenInBrowser: browserUrl !== null,
		portUrl: browserUrl ?? `http://localhost:${port.port}`,
		openExternal: () => {
			if (browserUrl !== null) openExternal(browserUrl);
		},
		openPrimary: () => openPort(port),
	};
}
