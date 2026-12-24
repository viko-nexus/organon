import type { LayerPage } from "./layerPage";

/** How a sidebar page opens: over the workspace, or over the chat pane too. */
export type LayerMode = "layer" | "fullPage";

/** The ⤢ choice made on the page open now. */
export interface LayerModeOverride {
	page: LayerPage;
	mode: LayerMode;
}

/** The open page's mode: the ⤢ choice made on it, else how it opens. */
export function resolveLayerMode(
	page: LayerPage,
	opensAs: LayerMode,
	override: LayerModeOverride | null,
): LayerMode {
	return override?.page === page ? override.mode : opensAs;
}
