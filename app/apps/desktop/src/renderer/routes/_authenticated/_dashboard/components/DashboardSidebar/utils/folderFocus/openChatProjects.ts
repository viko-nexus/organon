type Layout = {
	tabs?: ReadonlyArray<{ panes: Record<string, { kind: string }> }>;
};

export function openChatProjectIds(
	rows: ReadonlyArray<{
		sidebarState: { projectId: string | null; isHidden: boolean };
		paneLayout?: Layout;
		rightPaneLayout?: Layout;
	}>,
): Set<string> {
	return new Set(
		rows.flatMap((row) => {
			const { projectId, isHidden } = row.sidebarState;
			if (!projectId || isHidden) return [];
			const hasChat = [row.paneLayout, row.rightPaneLayout].some((layout) =>
				layout?.tabs?.some((tab) =>
					Object.values(tab.panes).some((pane) => pane.kind === "chat-v3"),
				),
			);
			return hasChat ? [projectId] : [];
		}),
	);
}
