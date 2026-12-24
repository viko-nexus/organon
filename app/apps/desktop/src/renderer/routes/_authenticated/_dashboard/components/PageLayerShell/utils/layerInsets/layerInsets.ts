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
 * How far the layer stays in from each side of the content area: it starts
 * at the sidebar's edge, over any panel the workspace has left of its center
 * area (a plain folder's Files view), and stops at the chat pane on the right.
 * With no center area (no workspace open, or the chat pane fills the
 * workspace), the layer covers the whole content area.
 */
export function layerInsets(container: Box, anchor: Box | null): LayerInsets {
	if (!anchor || anchor.width <= 0) return { left: 0, right: 0 };
	return {
		left: 0,
		right: Math.max(0, Math.round(container.right - anchor.right)),
	};
}
