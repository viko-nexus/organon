import type { PaneArea } from "../../components/WorkspaceSplitLayout";

/**
 * The area a close or new-tab hotkey acts on: the focused one, or under a
 * page layer only the chat pane the layer leaves visible (null: none).
 */
export function closeTargetArea({
	coveredByLayer,
	sideEdge,
	rightOpen,
	activeArea,
}: {
	coveredByLayer: boolean;
	/** Where the side panel sits; the layer covers it on the left. */
	sideEdge: "left" | "right";
	rightOpen: boolean;
	activeArea: PaneArea;
}): PaneArea | null {
	const area = rightOpen && activeArea === "right" ? "right" : "center";
	if (!coveredByLayer) return area;
	return area === "right" && sideEdge === "right" ? "right" : null;
}
