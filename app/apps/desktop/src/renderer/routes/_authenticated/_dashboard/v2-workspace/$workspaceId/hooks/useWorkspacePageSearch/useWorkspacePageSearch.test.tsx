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
const React = await import("react");
const { useWorkspacePageSearch } = await import("./useWorkspacePageSearch");

afterEach(cleanup);

/**
 * The app's route ids, rebuilt with a probe mounted above the routes the way
 * the page layer mounts the workspace page, outside the route's own match.
 */
function setup(initialEntry: string) {
	const seen: Array<Record<string, unknown>> = [];
	let mounts = 0;
	function Probe() {
		const search = useWorkspacePageSearch();
		seen.push({ ...search });
		React.useEffect(() => {
			mounts += 1;
		}, []);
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
		component: () => <div>mail</div>,
	});
	const router = createRouter({
		routeTree: rootRoute.addChildren([
			authenticated.addChildren([
				dashboard.addChildren([workspace.addChildren([workspacePage]), mail]),
			]),
		]),
		history: createMemoryHistory({ initialEntries: [initialEntry] }),
	});
	return { router, seen, mounts: () => mounts };
}

describe("useWorkspacePageSearch", () => {
	test("reads the search on the workspace route and none while another route shows", async () => {
		const { router, seen, mounts } = setup("/v2-workspace/w1?sessionId=s1");
		const view = render(<RouterProvider router={router as never} />);
		await act(() => router.load());
		await view.findByText("workspace");
		expect(seen.at(-1)).toEqual({ sessionId: "s1" });

		await act(() => router.navigate({ to: "/mail" } as never));
		await view.findByText("mail");
		expect(seen.at(-1)).toEqual({});

		await act(() =>
			router.navigate({
				to: "/v2-workspace/w1",
				search: { terminalId: "t1" },
			} as never),
		);
		await view.findByText("workspace");
		expect(seen.at(-1)).toEqual({ terminalId: "t1" });
		// Mounted once through both navigations: the reader never threw.
		expect(mounts()).toBe(1);
	});
});
