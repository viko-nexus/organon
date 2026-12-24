export const LAYER_MIN_WIDTH = 360;

export interface LayerWidth {
	width: number;
	min: number;
	max: number;
}

/**
 * A layer's width in the `available` space between the sidebar and the chat
 * pane: the saved width, or all of the space, kept between the minimum and
 * the chat pane. In less space than the minimum the layer fills it.
 */
export function layerWidth(
	saved: number | undefined,
	available: number,
	minWidth = LAYER_MIN_WIDTH,
): LayerWidth {
	const max = Math.max(0, Math.floor(available));
	const min = Math.min(minWidth, max);
	const wanted = saved ?? max;
	return { width: Math.min(max, Math.max(min, wanted)), min, max };
}
