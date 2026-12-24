import { eq } from "@tanstack/db";
import { useLiveQuery } from "@tanstack/react-db";
import { type ReactNode, useEffect, useMemo, useRef } from "react";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { StateScreenShell } from "renderer/routes/_authenticated/_dashboard/components/StateScreenShell";
import { WorkspaceNotFoundState } from "renderer/routes/_authenticated/_dashboard/components/WorkspaceNotFoundState";
import { useDashboardSidebarState } from "renderer/routes/_authenticated/hooks/useDashboardSidebarState";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import { useHostWorkspaces } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { useWorkspaceTransactionsStore } from "renderer/stores/workspace-creates";
import { useRemoteHostStatus } from "../../hooks/useRemoteHostStatus";
import { useWorkspaceMissVerdict } from "../../hooks/useWorkspaceMissVerdict";
import { WorkspaceProvider } from "../../providers/WorkspaceProvider";
import { WorkspaceCreateErrorState } from "../WorkspaceCreateErrorState";
import { WorkspaceCreatingState } from "../WorkspaceCreatingState";
import { WorkspaceHostIncompatibleState } from "../WorkspaceHostIncompatibleState";

/**
 * Resolves a workspace and provides it to `children`, or shows why it cannot.
 * The workspace route renders it, and so does the page layer, which keeps the
 * workspace mounted under a sidebar page (phase 22).
 */
export function V2WorkspaceScope({
	workspaceId,
	children,
}: {
	workspaceId: string;
	children: ReactNode;
}) {
	const collections = useCollections();
	const { ensureWorkspaceInSidebar } = useDashboardSidebarState();
	const pendingTransaction = useWorkspaceTransactionsStore((state) =>
		workspaceId ? (state.byWorkspaceId[workspaceId] ?? null) : null,
	);
	// The create transaction clears when the workspaces.create mutation
	// settles — not when the host-served row first arrives, which happens
	// mid-create before agent/terminal panes are seeded.
	const isCreatePending = pendingTransaction?.type === "insert";

	const { toggleShowPresetsBar } = useV2UserPreferences();
	electronTrpc.menu.subscribe.useSubscription(undefined, {
		onData: (event) => {
			if (event.type === "toggle-presets-bar") {
				toggleShowPresetsBar();
			}
		},
	});

	const {
		workspaces: hostWorkspaces,
		isReady,
		hostsSettled,
		cache,
	} = useHostWorkspaces();
	const hostWorkspace = useMemo(
		() =>
			workspaceId != null
				? (hostWorkspaces.find((candidate) => candidate.id === workspaceId) ??
					null)
				: null,
		[hostWorkspaces, workspaceId],
	);
	const workspace = hostWorkspace;
	const { data: failedEntries } = useLiveQuery(
		(q) =>
			q
				.from({ failed: collections.failedWorkspaceCreates })
				.where(({ failed }) => eq(failed.id, workspaceId ?? "")),
		[collections, workspaceId],
	);
	const failedEntry = failedEntries?.[0] ?? null;

	const lastEnsuredWorkspaceIdRef = useRef<string | null>(null);
	useEffect(() => {
		if (!workspace || lastEnsuredWorkspaceIdRef.current === workspace.id)
			return;
		lastEnsuredWorkspaceIdRef.current = workspace.id;
		ensureWorkspaceInSidebar(workspace.id, workspace.projectId);
	}, [ensureWorkspaceInSidebar, workspace]);

	const hostStatus = useRemoteHostStatus(workspace);

	// "Not found" is a verdict, not a cache read: a CLI-created workspace can
	// trail its own deep link (missed broadcast, second host-service instance,
	// stale boot snapshot), so the route forces a refetch and waits for it —
	// bounded — before declaring the id missing.
	const missConfirmed = useWorkspaceMissVerdict(
		{
			workspaceId,
			workspaceFound: workspace !== null,
			suspended: pendingTransaction !== null || failedEntry !== null,
			hostsEnumerated: hostsSettled,
			hasLiveTargets: cache.hasLiveTargets,
			mirrorSettled: isReady,
		},
		cache.refetchAll,
	);

	if (!workspace) {
		if (failedEntry) {
			return (
				<StateScreenShell>
					<WorkspaceCreateErrorState entry={failedEntry} />
				</StateScreenShell>
			);
		}
		if (!missConfirmed) {
			return <StateScreenShell>{null}</StateScreenShell>;
		}
		return (
			<StateScreenShell>
				<WorkspaceNotFoundState
					workspaceId={workspaceId}
					browseTo="/v2-workspaces"
				/>
			</StateScreenShell>
		);
	}

	if (isCreatePending) {
		return (
			<StateScreenShell>
				<WorkspaceCreatingState
					name={workspace.name}
					branch={workspace.branch ?? undefined}
					startedAt={pendingTransaction.createdAt.getTime()}
					workspaceReady={
						hostWorkspace ? Boolean(hostWorkspace.worktreePath) : true
					}
					isSession={workspace.type === "session"}
				/>
			</StateScreenShell>
		);
	}

	if (hostStatus.status === "incompatible") {
		return (
			<StateScreenShell>
				<WorkspaceHostIncompatibleState
					hostId={hostStatus.hostId}
					hostUrl={hostStatus.hostUrl}
					hostName={hostStatus.hostName}
					hostVersion={hostStatus.hostVersion}
					minVersion={hostStatus.minVersion}
					installSource={hostStatus.installSource}
				/>
			</StateScreenShell>
		);
	}
	if (hostStatus.status === "loading") {
		return <StateScreenShell>{null}</StateScreenShell>;
	}

	return (
		<WorkspaceProvider workspace={workspace}>{children}</WorkspaceProvider>
	);
}
