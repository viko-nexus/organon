import {
	createFileRoute,
	Outlet,
	useNavigate,
	useRouterState,
} from "@tanstack/react-router";
import { useEffect, useMemo } from "react";
import { CommandPaletteHost } from "renderer/commandPalette";
import { useWorkspaceNamingFailedToast } from "renderer/hooks/host-service/useWorkspaceNamingFailedToast";
import { useMatchRoute } from "renderer/hooks/useMatchRoute";
import { useOrganonShell } from "renderer/hooks/useOrganonShell";
import { useQuickCreateWorkspace } from "renderer/hooks/useQuickCreateWorkspace";
import { useHotkey } from "renderer/hotkeys";
import { messagesWebviews } from "renderer/lib/messages";
import { DashboardSidebar } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar";
import { DashboardSidebarPortsProvider } from "renderer/routes/_authenticated/_dashboard/components/DashboardSidebar/providers/DashboardSidebarPortsProvider";
import { WorkspaceSidebarPanel } from "renderer/routes/_authenticated/_dashboard/components/WorkspaceSidebarPanel";
import { useHistoryNavigationShortcuts } from "renderer/routes/_authenticated/_dashboard/hooks/useHistoryNavigationShortcuts";
import { useOpenNewWorkspaceInViewedProject } from "renderer/routes/_authenticated/_dashboard/hooks/useOpenNewWorkspaceInViewedProject";
import { useSeedDefaultBackups } from "renderer/routes/_authenticated/_dashboard/hooks/useSeedDefaultBackups";
import { LaptopPanel } from "renderer/routes/_authenticated/components/LaptopPanel";
import { useDevSeedV2Sidebar } from "renderer/routes/_authenticated/hooks/useDevSeedV2Sidebar";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { useAutomationFailuresStore } from "renderer/stores/automation-failures";
import { useDeleteWorkspaceIntent } from "renderer/stores/delete-workspace-intent";
import { usePortsDisplayMode } from "renderer/stores/inline-workspace-ports";
import {
	layerPageForPath,
	usePageLayerEnabled,
	usePageLayerStore,
} from "renderer/stores/page-layer";
import { useSidebarSectionsCollapseStore } from "renderer/stores/sidebar-sections-collapse";
import { syncPersistedStoreAcrossWindows } from "renderer/stores/syncPersistedStoreAcrossWindows";
import { useV2NotificationStore } from "renderer/stores/v2-notifications";
import { useWorkspaceSidebarStore } from "renderer/stores/workspace-sidebar-state";
import { ContentBoundary } from "../components/ContentBoundary";
import { AddRepositoryModals } from "./components/AddRepositoryModals";
import { ContentCard } from "./components/ContentCard";
import { NavigationRail } from "./components/NavigationRail";
import {
	PageLayerShell,
	useBackgroundWorkspaceId,
} from "./components/PageLayerShell";
import { ResourceGuardNotice } from "./components/ResourceGuardNotice";
import { TitleBar } from "./components/TitleBar";
import { TitleBarSlotsProvider } from "./providers/TitleBarSlotsProvider";
import { browserRuntimeRegistry } from "./v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/browserRuntimeRegistry";

export const Route = createFileRoute("/_authenticated/_dashboard")({
	component: DashboardLayout,
});

const relayoutWebviews = () => {
	browserRuntimeRegistry.relayout();
	messagesWebviews.relayout();
};

function DashboardLayout() {
	const navigate = useNavigate();

	const isOrganonShell = useOrganonShell();
	const portsDisplayMode = usePortsDisplayMode();
	const { workspaces: hostWorkspaces } = useHostWorkspaces();
	const quickCreateWorkspace = useQuickCreateWorkspace();
	useDevSeedV2Sidebar();
	useSeedDefaultBackups();
	useEffect(() => {
		const stopWorkspaceSidebarSync = syncPersistedStoreAcrossWindows(
			useWorkspaceSidebarStore,
		);
		const stopSectionCollapseSync = syncPersistedStoreAcrossWindows(
			useSidebarSectionsCollapseStore,
		);
		const stopAgentStateSync = syncPersistedStoreAcrossWindows(
			useV2NotificationStore,
		);
		const stopAutomationFailuresSync = syncPersistedStoreAcrossWindows(
			useAutomationFailuresStore,
		);

		return () => {
			stopWorkspaceSidebarSync();
			stopSectionCollapseSync();
			stopAgentStateSync();
			stopAutomationFailuresSync();
		};
	}, []);
	// Get current workspace from route to pre-select project in new workspace modal
	const matchRoute = useMatchRoute();
	const v2Match = matchRoute({
		to: "/v2-workspace/$workspaceId",
		fuzzy: true,
	});
	const currentWorkspaceId = v2Match !== false ? v2Match.workspaceId : null;
	useHistoryNavigationShortcuts();

	// Phase 22: sidebar pages open as a layer over the workspace, which stays
	// mounted under it. Off until the setting lands; off, nothing changes.
	const isPageLayerEnabled = usePageLayerEnabled();
	const pathname = useRouterState({
		select: (state) => state.location.pathname,
	});
	const layerPage = isPageLayerEnabled ? layerPageForPath(pathname) : null;
	const setBackgroundWorkspaceId = usePageLayerStore(
		(state) => state.setBackgroundWorkspaceId,
	);
	useEffect(() => {
		if (currentWorkspaceId) setBackgroundWorkspaceId(currentWorkspaceId);
	}, [currentWorkspaceId, setBackgroundWorkspaceId]);
	const backgroundWorkspaceId = useBackgroundWorkspaceId();
	const showsPageLayerShell =
		isPageLayerEnabled && (currentWorkspaceId !== null || layerPage !== null);

	const currentWorkspace = useMemo(
		() =>
			currentWorkspaceId != null
				? (hostWorkspaces.find(
						(workspace) => workspace.id === currentWorkspaceId,
					) ?? null)
				: null,
		[hostWorkspaces, currentWorkspaceId],
	);
	const openNewWorkspaceInViewedProject = useOpenNewWorkspaceInViewedProject();
	useWorkspaceNamingFailedToast();

	const toggleWorkspaceSidebarCollapsed = useWorkspaceSidebarStore(
		(s) => s.toggleCollapsed,
	);
	const isWorkspaceSidebarCollapsed = useWorkspaceSidebarStore((s) =>
		s.isCollapsed(),
	);

	// Global hotkeys for dashboard
	useHotkey("OPEN_SETTINGS", () => navigate({ to: "/settings/account" }));
	useHotkey("SHOW_HOTKEYS", () => navigate({ to: "/settings/keyboard" }), {
		ignoreEventWhen: (e) => e.defaultPrevented,
	});
	useHotkey("TOGGLE_WORKSPACE_SIDEBAR", toggleWorkspaceSidebarCollapsed);
	useHotkey("NEW_WORKSPACE", () => openNewWorkspaceInViewedProject());
	useHotkey("QUICK_CREATE_WORKSPACE", () =>
		quickCreateWorkspace(currentWorkspace?.projectId ?? null),
	);

	useHotkey(
		"CLOSE_WORKSPACE",
		() => {
			if (currentWorkspaceId && currentWorkspace) {
				useDeleteWorkspaceIntent.getState().request({
					workspaceId: currentWorkspaceId,
					workspaceName:
						currentWorkspace.name || (currentWorkspace.branch ?? ""),
				});
			}
		},
		{ enabled: !!currentWorkspaceId && !!currentWorkspace },
	);

	// The collapsed rail's top strip continues the page's header row, so the
	// panel must not draw its own full-height border: the sidebar's inner
	// border, which stops below the strip, is the only divider.
	const railContinuesHeaderRow = isWorkspaceSidebarCollapsed;

	const sidebarPanel = (
		<WorkspaceSidebarPanel
			className={railContinuesHeaderRow ? "border-r-0" : undefined}
		>
			<DashboardSidebar isCollapsed={isWorkspaceSidebarCollapsed} />
		</WorkspaceSidebarPanel>
	);

	// Mounted here, beside every page, so its shells and pages live on while
	// another page is shown; only Mail and Messages show it.
	const showsLaptopPanel =
		matchRoute({ to: "/mail", fuzzy: true }) !== false ||
		matchRoute({ to: "/messages", fuzzy: true }) !== false;
	const content = (
		<>
			{showsPageLayerShell ? (
				<PageLayerShell
					workspaceId={currentWorkspaceId ?? backgroundWorkspaceId}
					page={layerPage}
				>
					{layerPage !== null && (
						<ContentBoundary>
							<Outlet />
						</ContentBoundary>
					)}
				</PageLayerShell>
			) : (
				<ContentBoundary>
					<Outlet />
				</ContentBoundary>
			)}
			<LaptopPanel shown={showsLaptopPanel} />
		</>
	);

	const mounts = (
		<>
			<AddRepositoryModals />
			<ResourceGuardNotice />
		</>
	);

	return (
		// The single ports-data provider for both layout modes. It lives up here
		// (not in the sidebar) because in topbar mode the pill renders inside
		// subtrees that remount on workspace navigation (TopBar / the workspace
		// tab bar) — the data must survive those remounts or the pill blinks out
		// for the first empty-data frames. The inline chip in the sidebar reads
		// the same context; polling stays off when nothing renders ports (a
		// collapsed/closed sidebar in inline mode).
		<DashboardSidebarPortsProvider
			enabled={portsDisplayMode === "topbar" || !isWorkspaceSidebarCollapsed}
		>
			{isOrganonShell ? (
				<>
					<CommandPaletteHost />
					<TitleBarSlotsProvider>
						<div className="flex h-full w-full flex-col overflow-hidden bg-shell-frame">
							<TitleBar />
							<div className="flex min-h-0 flex-1">
								<NavigationRail />
								<WorkspaceSidebarPanel
									collapsedWidth={0}
									slides
									onLayoutFrame={relayoutWebviews}
									className="mb-1.5 h-auto self-stretch rounded-l-[10px] border-y border-l border-r-0 bg-sidebar [--sidebar:var(--shell-sidebar)]"
								>
									<DashboardSidebar />
								</WorkspaceSidebarPanel>
								<ContentCard joinsSidebar={!isWorkspaceSidebarCollapsed}>
									{content}
								</ContentCard>
							</div>
						</div>
					</TitleBarSlotsProvider>
					{mounts}
				</>
			) : (
				<div className="flex h-full w-full overflow-hidden">
					<CommandPaletteHost />
					{sidebarPanel}
					<div className="flex flex-1 flex-col min-w-0 min-h-0">
						<div className="flex flex-1 min-h-0 min-w-0 overflow-hidden">
							<div className="relative flex flex-1 min-h-0 min-w-0">
								{content}
							</div>
						</div>
					</div>
					{mounts}
				</div>
			)}
		</DashboardSidebarPortsProvider>
	);
}
