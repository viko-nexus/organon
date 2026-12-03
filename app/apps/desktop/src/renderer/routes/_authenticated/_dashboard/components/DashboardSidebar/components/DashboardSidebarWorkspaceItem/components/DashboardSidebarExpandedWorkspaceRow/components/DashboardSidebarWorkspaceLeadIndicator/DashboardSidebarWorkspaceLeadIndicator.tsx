import { WaveSpinner } from "@organon/ui/atoms/WaveSpinner";
import { cn } from "@organon/ui/utils";
import type { ReactNode } from "react";
import { StatusIndicator } from "renderer/screens/main/components/StatusIndicator";
import type { ActivePaneStatus } from "shared/tabs-types";
import type { DashboardSidebarWorkspacePullRequest } from "../../../../../../types";
import {
	PR_COLOR_BY_STATE,
	PR_ICON_BY_STATE,
} from "../../../DashboardSidebarWorkspaceIcon";

interface DashboardSidebarWorkspaceLeadIndicatorProps {
	workspaceStatus: ActivePaneStatus | null;
	isCreatePending: boolean;
	pullRequestState: DashboardSidebarWorkspacePullRequest["state"] | null;
}

/** One glyph by precedence: creating, live agent state, PR state, then idle. */
type LeadKind = "creating" | "working" | "status" | "pull-request" | "idle";

function pickLead({
	workspaceStatus,
	isCreatePending,
	pullRequestState,
}: DashboardSidebarWorkspaceLeadIndicatorProps): {
	leadKind: LeadKind;
	lead: ReactNode;
} {
	if (isCreatePending) {
		return {
			leadKind: "creating",
			lead: <WaveSpinner className="text-muted-foreground/60" />,
		};
	}
	if (workspaceStatus === "working") {
		return {
			leadKind: "working",
			lead: <WaveSpinner className="text-foreground/80" />,
		};
	}
	if (workspaceStatus) {
		return {
			leadKind: "status",
			lead: <StatusIndicator status={workspaceStatus} />,
		};
	}
	if (pullRequestState) {
		const PrIcon = PR_ICON_BY_STATE[pullRequestState];
		return {
			leadKind: "pull-request",
			lead: (
				<PrIcon
					className={cn("size-3", PR_COLOR_BY_STATE[pullRequestState])}
					strokeWidth={2}
				/>
			),
		};
	}
	return {
		leadKind: "idle",
		lead: <span className="size-1.5 rounded-full bg-muted-foreground/50" />,
	};
}

export function DashboardSidebarWorkspaceLeadIndicator({
	workspaceStatus,
	isCreatePending,
	pullRequestState,
}: DashboardSidebarWorkspaceLeadIndicatorProps) {
	const { leadKind, lead } = pickLead({
		workspaceStatus,
		isCreatePending,
		pullRequestState,
	});
	return (
		<span className="contents" data-lead={leadKind}>
			{lead}
		</span>
	);
}
