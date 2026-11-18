import { useOrganonShell } from "renderer/hooks/useOrganonShell";
import { useWorkspaceSidebarStore } from "renderer/stores/workspace-sidebar-state";

/** True while the sidebar is a rail: every header in the window's top row joins one band. */
export function useCollapsedSidebarBand(): boolean {
	const isOrganonShell = useOrganonShell();
	const isSidebarCollapsed = useWorkspaceSidebarStore((s) => s.isCollapsed());
	return !isOrganonShell && isSidebarCollapsed;
}
