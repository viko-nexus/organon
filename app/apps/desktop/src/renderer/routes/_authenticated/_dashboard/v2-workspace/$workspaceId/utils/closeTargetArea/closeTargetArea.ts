import type { PageLayerCover } from "renderer/routes/_authenticated/_dashboard/components/PageLayerShell/PageLayerAnchorContext";
import type { PaneArea } from "../../components/WorkspaceSplitLayout";

/**
 * The area a close or new-tab hotkey acts on: the focused one, or under a
 * page layer only the chat pane the layer leaves visible, and only while
 * focus is in it (null: none).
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
	const inChatPane = Boolean(focused?.closest('[data-pane-area="right"]'));
	return cover === "partial" && sideEdge === "right" && rightOpen && inChatPane
		? "right"
		: null;
}
