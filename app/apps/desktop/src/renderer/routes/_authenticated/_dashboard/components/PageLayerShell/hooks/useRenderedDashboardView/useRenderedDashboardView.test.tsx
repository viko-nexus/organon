import { afterEach, describe, expect, mock, test } from "bun:test";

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
const { getDispatchChord, HotkeysSuspendedContext, useHotkey } = await import(
	"renderer/hotkeys"
);
const { useRenderedDashboardView } = await import("./useRenderedDashboardView");

type View = ReturnType<typeof useRenderedDashboardView>;

function pressClosePane() {
	const parts = (getDispatchChord("CLOSE_PANE") ?? "").split("+");
	const letter = parts.at(-1) ?? "";
	const init: KeyboardEventInit = {
		key: letter,
		code: `Key${letter.toUpperCase()}`,
		metaKey: parts.includes("meta"),
		ctrlKey: parts.includes("ctrl"),
		shiftKey: parts.includes("shift"),
		altKey: parts.includes("alt"),
		bubbles: true,
		cancelable: true,
	};
	act(() => {
		document.dispatchEvent(new KeyboardEvent("keydown", init));
		document.dispatchEvent(new KeyboardEvent("keyup", init));
	});
}

afterEach(cleanup);

/**
 * The app's route ids, with Mail's code still loading: the window in which
 * the location says /mail while the workspace route is still rendered.
 */
function setup() {
	const seen: View[] = [];
	const closePane = mock(() => {});
	function WorkspacePage() {
		useHotkey("CLOSE_PANE", closePane);
		return <div>workspace</div>;
	}
	let finishMailLoad = () => {};
	const mailLoad = new Promise<void>((resolve) => {
		finishMailLoad = resolve;
	});
	// The dashboard layout's wiring: the workspace's hotkeys are suspended
	// while the view covers it.
	function Dashboard() {
		const view = useRenderedDashboardView();
		seen.push(view);
		return (
			<HotkeysSuspendedContext.Provider value={view.coversWorkspace}>
				<Outlet />
			</HotkeysSuspendedContext.Provider>
		);
	}
	const rootRoute = createRootRoute({ component: Dashboard });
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
		component: WorkspacePage,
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
	return { router, seen, finishMailLoad, closePane };
}

describe("useRenderedDashboardView", () => {
	test("keeps showing the workspace until the layer page is rendered, with its hotkeys off", async () => {
		const { router, seen, finishMailLoad, closePane } = setup();
		const view = render(<RouterProvider router={router as never} />);
		await act(() => router.load());
		await view.findByText("workspace");
		expect(seen.at(-1)).toEqual({
			workspaceId: "w1",
			layerPage: null,
			coversWorkspace: false,
		});
		pressClosePane();
		expect(closePane).toHaveBeenCalledTimes(1);

		let navigation: Promise<void> = Promise.resolve();
		await act(async () => {
			navigation = router.navigate({ to: "/mail" } as never);
			await new Promise((resolve) => setTimeout(resolve, 20));
		});
		// The location moved; the rendered route did not.
		expect(router.state.location.pathname).toBe("/mail");
		expect(view.queryByText("workspace")).not.toBeNull();
		// The layer is not drawn yet, but the workspace already takes no keys.
		expect(seen.at(-1)).toEqual({
			workspaceId: "w1",
			layerPage: null,
			coversWorkspace: true,
		});
		pressClosePane();
		expect(closePane).toHaveBeenCalledTimes(1);

		await act(async () => {
			finishMailLoad();
			await navigation;
		});
		await view.findByText("mail");
		expect(seen.at(-1)).toEqual({
			workspaceId: null,
			layerPage: "mail",
			coversWorkspace: true,
		});
	});
});
