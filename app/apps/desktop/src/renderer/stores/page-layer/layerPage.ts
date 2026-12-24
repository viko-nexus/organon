/** The sidebar pages that open as a layer over the workspace (D-115). */
export type LayerPage =
	| "pullRequests"
	| "messages"
	| "workspaces"
	| "mail"
	| "servers"
	| "usage";

const LAYER_PAGE_BY_SEGMENT: Readonly<Record<string, LayerPage>> = {
	"pull-requests": "pullRequests",
	messages: "messages",
	"v2-workspaces": "workspaces",
	mail: "mail",
	servers: "servers",
	usage: "usage",
};

/** The layer page a route path shows, or null for any other route. */
export function layerPageForPath(pathname: string): LayerPage | null {
	const segment = pathname.split("/").find(Boolean) ?? "";
	return Object.hasOwn(LAYER_PAGE_BY_SEGMENT, segment)
		? LAYER_PAGE_BY_SEGMENT[segment]
		: null;
}
