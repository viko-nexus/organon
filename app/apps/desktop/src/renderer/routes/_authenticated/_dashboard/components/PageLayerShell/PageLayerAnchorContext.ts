import { createContext, useContext } from "react";

type SetAnchor = (element: HTMLElement | null) => void;

const noAnchor: SetAnchor = () => {};

/** The workspace's center area registers itself here as the area a layer covers. */
export const PageLayerAnchorContext = createContext<SetAnchor>(noAnchor);

export const usePageLayerAnchor = () => useContext(PageLayerAnchorContext);
