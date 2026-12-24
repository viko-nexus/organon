export const LAYER_MIN_WIDTH = 360;
const LAYER_DEFAULT_SHARE = 0.6;

export interface LayerWidth {
	width: number;
	min: number;
	max: number;
}

/**
 * A layer's width in the `available` space between the sidebar and the chat
 * pane: the saved width, or 60% of the space, kept between the minimum and
 * the chat pane. In less space than the minimum the layer fills it.
 */
export function layerWidth(
	saved: number | undefined,
	available: number,
): LayerWidth {
	const max = Math.max(0, Math.floor(available));
	const min = Math.min(LAYER_MIN_WIDTH, max);
	const wanted = saved ?? Math.round(max * LAYER_DEFAULT_SHARE);
	return { width: Math.min(max, Math.max(min, wanted)), min, max };
}
