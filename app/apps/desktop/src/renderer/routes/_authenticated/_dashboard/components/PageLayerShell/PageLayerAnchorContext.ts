import { createContext, useContext } from "react";

type SetAnchor = (element: HTMLElement | null) => void;

const noAnchor: SetAnchor = () => {};

/** The workspace's center area registers itself here as the area a layer covers. */
export const PageLayerAnchorContext = createContext<SetAnchor>(noAnchor);

export const usePageLayerAnchor = () => useContext(PageLayerAnchorContext);

/**
 * How much of the workspace it wraps a layer covers: none, all but the chat
 * pane (a drawer), or all of it (full page).
 */
export type PageLayerCover = "none" | "partial" | "full";

export const PageLayerCoveredContext = createContext<PageLayerCover>("none");

/** True while a layer covers the workspace it wraps. */
export const usePageLayerCovered = () =>
	useContext(PageLayerCoveredContext) !== "none";

export const usePageLayerCover = () => useContext(PageLayerCoveredContext);
