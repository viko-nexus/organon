import { useRouterState } from "@tanstack/react-router";
import { type LayerPage, layerPageForPath } from "renderer/stores/page-layer";

const WORKSPACE_ROUTE_ID =
	"/_authenticated/_dashboard/v2-workspace/$workspaceId";

interface RenderedMatch {
	routeId: string;
	pathname: string;
	params: Record<string, string>;
}

/** The workspace id a rendered match list shows, if any. */
export function renderedWorkspaceId(
	matches: readonly RenderedMatch[],
): string | null {
	return (
		matches.find((match) => match.routeId === WORKSPACE_ROUTE_ID)?.params
			.workspaceId ?? null
	);
}

/** The layer page a rendered match list shows, if any. */
export function renderedLayerPage(
	matches: readonly RenderedMatch[],
): LayerPage | null {
	const deepest = matches.at(-1);
	return deepest ? layerPageForPath(deepest.pathname) : null;
}

/**
 * What the dashboard renders, read from the rendered matches, not from the
 * location. The router moves the location at once but keeps rendering the
 * old matches until the next route's code and loaders are in, so a layer
 * shown for the new location would hold the old route in its <Outlet />: a
 * second, live copy of the workspace (the ⌘W that closed a hidden terminal,
 * phase 22 E2E 2026-12-24).
 *
 * `coversWorkspace` is true from the moment the location is a layer page,
 * before the layer is drawn: in that wait the workspace must already take
 * no keys (phase 22 follow-up E2E, F1).
 */
export function useRenderedDashboardView(): {
	workspaceId: string | null;
	layerPage: LayerPage | null;
	coversWorkspace: boolean;
} {
	const workspaceId = useRouterState({
		select: (state) => renderedWorkspaceId(state.matches as RenderedMatch[]),
	});
	const layerPage = useRouterState({
		select: (state) => renderedLayerPage(state.matches as RenderedMatch[]),
	});
	const locationIsLayer = useRouterState({
		select: (state) => layerPageForPath(state.location.pathname) !== null,
	});
	return {
		workspaceId,
		layerPage,
		coversWorkspace: layerPage !== null || locationIsLayer,
	};
}
