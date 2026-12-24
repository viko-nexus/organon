import type { PageLayerCover } from "renderer/routes/_authenticated/_dashboard/components/PageLayerShell/PageLayerAnchorContext";
import type { PaneArea } from "../../components/WorkspaceSplitLayout";

/**
 * The area a close or new-tab hotkey acts on: the focused one, or under a
 * page layer only the chat pane the layer leaves visible, and only while
 * focus is in it or it was clicked last (null: none).
 */
export function closeTargetArea({
	cover,
	sideEdge,
	rightOpen,
	activeArea,
	focused,
}: {
	cover: PageLayerCover;
	/** Where the side panel sits; the layer covers it on the left. */
	sideEdge: "left" | "right";
	rightOpen: boolean;
	activeArea: PaneArea;
	/** document.activeElement: under a layer, the last focused area may be stale. */
	focused: Element | null;
}): PaneArea | null {
	if (cover === "none") {
		return rightOpen && activeArea === "right" ? "right" : "center";
	}
	// A click on a tab or empty pane space leaves focus on the body; the
	// page resets activeArea to center when a layer opens, so "right" here
	// means a click in the chat pane since then. Focus in the drawer is not body.
	const inChatPane =
		Boolean(focused?.closest('[data-pane-area="right"]')) ||
		(focused === document.body && activeArea === "right");
	return cover === "partial" && sideEdge === "right" && rightOpen && inChatPane
		? "right"
		: null;
}
