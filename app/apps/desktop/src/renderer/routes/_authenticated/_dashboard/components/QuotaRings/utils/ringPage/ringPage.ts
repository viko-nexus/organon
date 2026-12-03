const RING_PX = 36;
const ROW_GAP_PX = 2;
const CHEVRON_PX = 16;

/** How many ring groups a row of `width` px shows: all, or as many as fit beside the two chevrons. */
export function ringsThatFitInRow(width: number, total: number): number {
	if (total * RING_PX + (total - 1) * ROW_GAP_PX <= width) return total;
	const room = width - 2 * (CHEVRON_PX + ROW_GAP_PX);
	return Math.max(1, Math.floor((room + ROW_GAP_PX) / (RING_PX + ROW_GAP_PX)));
}

/** The ring groups in view: `fit` of them from `start`, kept in range. */
export function ringPage(
	total: number,
	fit: number,
	start: number,
): { start: number; end: number } {
	const size = Math.max(0, Math.min(fit, total));
	const first = Math.min(Math.max(0, start), total - size);
	return { start: first, end: first + size };
}
