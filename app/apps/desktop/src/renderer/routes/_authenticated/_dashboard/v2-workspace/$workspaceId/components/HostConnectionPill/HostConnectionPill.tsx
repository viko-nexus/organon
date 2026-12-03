import { useLingui } from "@lingui/react/macro";
import { i18n } from "@organon/i18n";
import { useWorkspaceHostUrl } from "@organon/workspace-client";
import { Link } from "@tanstack/react-router";
import { useKnownHosts } from "renderer/hooks/known-hosts/useKnownHosts";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useHostReachability } from "../../../hooks/useHostReachability";
import { useWorkspace } from "../../../providers/WorkspaceProvider";
import { LOCAL_HOST_SERVICE_DETAIL } from "../../../providers/WorkspaceProvider/utils/localHostServiceDetail";
import { useChatSessionChecksFailing } from "../../hooks/usePaneRegistry/components/ChatPane/components/AcpChatPane/hooks/useChatSessionLiveness";
import { ConnectionPill } from "../ConnectionPill";

/** The open workspace's host connection, shown only while it is not answering. */
export function HostConnectionPill() {
	const { t } = useLingui();
	const { workspace } = useWorkspace();
	const hostUrl = useWorkspaceHostUrl();
	const { machineId, hostServiceStatus } = useLocalHostService();
	const {
		isDegraded,
		isAccessDenied,
		isReconnecting,
		hasConnected,
		detail: reachabilityDetail,
		retry: onRetry,
	} = useHostReachability(hostUrl);
	const { failing: checksFailing, retry: retryChecks } =
		useChatSessionChecksFailing(hostUrl);
	const { hosts: hostRows } = useKnownHosts();
	const isLocalRestartInFlight =
		workspace.hostId === machineId && hostServiceStatus === "starting";
	const isCheckFailing =
		checksFailing && !isDegraded && !isAccessDenied && !isLocalRestartInFlight;
	const settingsHostId = workspace.hostId;
	const hostRow = hostRows.find(
		(host) =>
			host.organizationId === workspace.organizationId &&
			host.machineId === workspace.hostId,
	);
	const hostName =
		hostRow?.name ??
		(workspace.hostId === machineId
			? t({ message: "This device" })
			: t({ message: "Unknown host" }));
	const detail = isLocalRestartInFlight
		? i18n._(LOCAL_HOST_SERVICE_DETAIL.starting)
		: isCheckFailing
			? workspace.hostId === machineId
				? t({
						message:
							"Try again, or restart the host service from the Organon tray menu.",
					})
				: t({
						message: "Please try again, or restart Organon on that device.",
					})
			: reachabilityDetail;
	const isDialing =
		!isAccessDenied &&
		(isReconnecting || isLocalRestartInFlight || isCheckFailing);
	const label = isCheckFailing
		? t({ message: "Can't reach the host" })
		: isAccessDenied
			? t({ message: "Access denied" })
			: isLocalRestartInFlight
				? t({ message: "Restarting…" })
				: !isReconnecting
					? t({ message: "Disconnected" })
					: hasConnected
						? t({ message: "Reconnecting…" })
						: t({ message: "Connecting…" });

	if (!isDegraded && !isAccessDenied && !isCheckFailing) return null;

	return (
		<ConnectionPill
			label={label}
			detail={detail}
			title={hostName}
			dialing={isDialing}
			denied={isAccessDenied}
			actions={
				settingsHostId ? (
					<Link
						to="/settings/hosts/$hostId"
						params={{ hostId: settingsHostId }}
						className="shrink-0 rounded-full px-2.5 py-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
					>
						{t({ message: "Host settings" })}
					</Link>
				) : null
			}
			onRetry={isCheckFailing ? retryChecks : onRetry}
		/>
	);
}
