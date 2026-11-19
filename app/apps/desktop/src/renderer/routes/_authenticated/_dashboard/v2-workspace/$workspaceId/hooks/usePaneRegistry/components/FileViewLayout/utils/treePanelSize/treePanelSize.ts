/** The tree keeps a pixel width; react-resizable-panels sizes in percent. */
export const TREE_DEFAULT_WIDTH = 260;
export const TREE_MIN_WIDTH = 180;
export const TREE_MAX_SIZE = 60;

const UNMEASURED_SIZE = 35;
const UNMEASURED_MIN_SIZE = 20;

function isMeasured(containerWidth: number | null): containerWidth is number {
	return containerWidth !== null && containerWidth > 0;
}

export function treeMinSizeForWidth(containerWidth: number | null): number {
	if (!isMeasured(containerWidth)) return UNMEASURED_MIN_SIZE;
	return Math.min((TREE_MIN_WIDTH / containerWidth) * 100, TREE_MAX_SIZE);
}

export function treeSizeForWidth(
	containerWidth: number | null,
	treeWidth: number,
): number {
	if (!isMeasured(containerWidth)) return UNMEASURED_SIZE;
	const size = (treeWidth / containerWidth) * 100;
	return Math.min(
		Math.max(size, treeMinSizeForWidth(containerWidth)),
		TREE_MAX_SIZE,
	);
}

export function treeWidthForSize(containerWidth: number, size: number): number {
	return (size / 100) * containerWidth;
}
