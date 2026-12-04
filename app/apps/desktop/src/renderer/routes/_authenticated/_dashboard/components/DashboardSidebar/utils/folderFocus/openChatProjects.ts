import { agentRunState } from "@organon/shared/agent-status";

type Layout = {
	tabs?: ReadonlyArray<{
		panes: Record<string, { kind: string; data?: unknown }>;
	}>;
};

export function openChatProjectIds(
	rows: ReadonlyArray<{
		sidebarState: { projectId: string | null; isHidden: boolean };
		paneLayout?: Layout;
		rightPaneLayout?: Layout;
	}>,
	bindingGroups: ReadonlyArray<
		ReadonlyArray<{ chatSessionId?: string | null; lastEventType: string }>
	> = [],
): Set<string> {
	const liveSessionIds = new Set(
		bindingGroups.flatMap((bindings) =>
			bindings.flatMap((binding) =>
				binding.chatSessionId && agentRunState(binding.lastEventType) !== "idle"
					? [binding.chatSessionId]
					: [],
			),
		),
	);
	return new Set(
		rows.flatMap((row) => {
			const { projectId, isHidden } = row.sidebarState;
			if (!projectId || isHidden) return [];
			const hasChat = [row.paneLayout, row.rightPaneLayout].some((layout) =>
				layout?.tabs?.some((tab) =>
					Object.values(tab.panes).some((pane) => {
						if (
							pane.kind !== "chat-v3" ||
							!pane.data ||
							typeof pane.data !== "object"
						)
							return false;
						const { sessionId } = pane.data as { sessionId?: unknown };
						return (
							typeof sessionId === "string" && liveSessionIds.has(sessionId)
						);
					}),
				),
			);
			return hasChat ? [projectId] : [];
		}),
	);
}
