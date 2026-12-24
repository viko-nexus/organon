import { afterEach, describe, expect, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, render } = await import("@testing-library/react");
const {
	createMemoryHistory,
	createRootRoute,
	createRoute,
	createRouter,
	Outlet,
	RouterProvider,
} = await import("@tanstack/react-router");
const { useRenderedDashboardView } = await import("./useRenderedDashboardView");

afterEach(cleanup);

/**
 * The app's route ids, with Mail's code still loading: the window in which
 * the location says /mail while the workspace route is still rendered.
 */
function setup() {
	const seen: Array<{ workspaceId: string | null; layerPage: string | null }> =
		[];
	let finishMailLoad = () => {};
	const mailLoad = new Promise<void>((resolve) => {
		finishMailLoad = resolve;
	});
	function Probe() {
		seen.push(useRenderedDashboardView());
		return null;
	}
	const rootRoute = createRootRoute({
		component: () => (
			<>
				<Probe />
				<Outlet />
			</>
		),
	});
	const authenticated = createRoute({
		getParentRoute: () => rootRoute,
		id: "_authenticated",
	});
	const dashboard = createRoute({
		getParentRoute: () => authenticated,
		id: "_dashboard",
	});
	const workspace = createRoute({
		getParentRoute: () => dashboard,
		path: "v2-workspace/$workspaceId",
	});
	const workspacePage = createRoute({
		getParentRoute: () => workspace,
		path: "/",
		component: () => <div>workspace</div>,
	});
	const mail = createRoute({
		getParentRoute: () => dashboard,
		path: "mail",
		loader: () => mailLoad,
		pendingMs: 60_000,
		component: () => <div>mail</div>,
	});
	const router = createRouter({
		routeTree: rootRoute.addChildren([
			authenticated.addChildren([
				dashboard.addChildren([workspace.addChildren([workspacePage]), mail]),
			]),
		]),
		history: createMemoryHistory({ initialEntries: ["/v2-workspace/w1"] }),
	});
	return { router, seen, finishMailLoad };
}

describe("useRenderedDashboardView", () => {
	test("keeps showing the workspace until the layer page is rendered", async () => {
		const { router, seen, finishMailLoad } = setup();
		const view = render(<RouterProvider router={router as never} />);
		await act(() => router.load());
		await view.findByText("workspace");
		expect(seen.at(-1)).toEqual({ workspaceId: "w1", layerPage: null });

		let navigation: Promise<void> = Promise.resolve();
		await act(async () => {
			navigation = router.navigate({ to: "/mail" } as never);
			await new Promise((resolve) => setTimeout(resolve, 20));
		});
		// The location moved; the rendered route did not.
		expect(router.state.location.pathname).toBe("/mail");
		expect(view.queryByText("workspace")).not.toBeNull();
		expect(seen.at(-1)).toEqual({ workspaceId: "w1", layerPage: null });

		await act(async () => {
			finishMailLoad();
			await navigation;
		});
		await view.findByText("mail");
		expect(seen.at(-1)).toEqual({ workspaceId: null, layerPage: "mail" });
	});
});
