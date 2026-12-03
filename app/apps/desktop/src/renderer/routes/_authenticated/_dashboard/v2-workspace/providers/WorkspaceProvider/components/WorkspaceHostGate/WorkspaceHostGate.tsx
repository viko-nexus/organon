import type { ReactNode } from "react";
import type { HostShapedWorkspace } from "renderer/hooks/host-workspaces/useHostWorkspaces";

/** Keeps loaded panes mounted around the workspace content. */
export function WorkspaceHostGate({
	children,
}: {
	workspace: HostShapedWorkspace;
	children: ReactNode;
}) {
	// The wrapper renders unconditionally — dropping it when the host is
	// reachable would move `children` in the tree and remount the whole
	// workspace on every reconnect.
	return (
		<div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
			<div className="flex min-h-0 min-w-0 flex-1">{children}</div>
		</div>
	);
}
