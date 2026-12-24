interface Box {
	left: number;
	right: number;
	width: number;
}

export interface LayerInsets {
	left: number;
	right: number;
}

/**
 * How far the layer stays in from each side of the content area so it covers
 * only the workspace's center area and leaves the chat pane uncovered. With no
 * center area (no workspace open, or the chat pane fills the workspace), the
 * layer covers the whole content area.
 */
export function layerInsets(container: Box, anchor: Box | null): LayerInsets {
	if (!anchor || anchor.width <= 0) return { left: 0, right: 0 };
	return {
		left: Math.max(0, Math.round(anchor.left - container.left)),
		right: Math.max(0, Math.round(container.right - anchor.right)),
	};
}
