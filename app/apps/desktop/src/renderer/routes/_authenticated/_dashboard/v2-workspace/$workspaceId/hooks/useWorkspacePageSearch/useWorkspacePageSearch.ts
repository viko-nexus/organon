import { useMatch } from "@tanstack/react-router";
import type { V2WorkspaceUrlOpenTarget } from "../../utils/openUrlInV2Workspace";

export interface WorkspaceSearch {
	sessionId?: string;
	terminalId?: string;
	focusRequestId?: string;
	/** Deep link from the sidebar's agents chip into a subagent transcript. */
	subagentTerminalId?: string;
	subagentId?: string;
	subagentAgentId?: string;
	subagentType?: string;
	openUrl?: string;
	openUrlTarget?: V2WorkspaceUrlOpenTarget;
	openUrlRequestId?: string;
}

const WORKSPACE_PAGE_ROUTE_ID =
	"/_authenticated/_dashboard/v2-workspace/$workspaceId/";

const NO_SEARCH: WorkspaceSearch = {};

/**
 * The workspace page's search. The page layer keeps the page mounted while a
 * sidebar page's route shows over it (phase 22); the page then has no search.
 */
export function useWorkspacePageSearch(): WorkspaceSearch {
	return (
		useMatch({ from: WORKSPACE_PAGE_ROUTE_ID, shouldThrow: false })?.search ??
		NO_SEARCH
	);
}
