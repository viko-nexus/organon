import type { TitleBarSideBox } from "../../../../providers/TitleBarSlotsProvider";

/**
 * The CSS `flex` of the title bar slot above the side pane, so the slot spans
 * the pane. A right pane runs to the window controls inset; a left pane starts
 * where the title bar's leading controls end (`leadingRight`).
 */
export function sideSlotFlex(
	box: TitleBarSideBox,
	leadingRight: number,
	insetWidth: string,
): string {
	if (box.edge === "left") {
		return `0 1 ${Math.max(0, box.extent - leadingRight)}px`;
	}
	return `0 1 max(0px, calc(${box.extent}px - ${insetWidth}))`;
}
