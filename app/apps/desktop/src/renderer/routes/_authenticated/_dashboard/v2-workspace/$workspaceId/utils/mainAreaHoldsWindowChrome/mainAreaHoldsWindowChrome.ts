/**
 * Whether the agent area's tab bar holds the window controls (sidebar toggle,
 * back and forward) while the sidebar is collapsed: it does whenever it is the
 * leftmost header, which includes a left side area that is closed.
 */
export function mainAreaHoldsWindowChrome(
	sideEdge: "left" | "right",
	sideMode: "closed" | "open" | "expanded",
): boolean {
	return sideEdge === "right" || sideMode === "closed";
}
