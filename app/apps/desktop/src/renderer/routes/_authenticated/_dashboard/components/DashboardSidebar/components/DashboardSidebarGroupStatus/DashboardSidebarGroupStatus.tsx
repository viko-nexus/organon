import { WaveSpinner } from "@organon/ui/atoms/WaveSpinner";
import {
	getStatusTooltip,
	StatusIndicator,
} from "renderer/screens/main/components/StatusIndicator";
import { useSidebarWorkspaceStatuses } from "../../providers/DashboardSidebarWorkspaceStatusProvider";
import { highestGroupStatus } from "./highestGroupStatus";

/**
 * The most urgent agent status inside a collapsed project or folder, drawn as
 * a workspace row draws it. Nothing when every agent is idle.
 */
export function DashboardSidebarGroupStatus({
	workspaceIds,
}: {
	workspaceIds: readonly string[];
}) {
	const status = highestGroupStatus(
		useSidebarWorkspaceStatuses(),
		workspaceIds,
	);
	if (!status) return null;
	return (
		<span
			className="flex items-center"
			title={getStatusTooltip(status)}
			data-group-status={status}
		>
			{status === "working" ? (
				<WaveSpinner className="text-foreground/80" />
			) : (
				<StatusIndicator status={status} />
			)}
		</span>
	);
}
