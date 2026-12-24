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
	RouterProvider,
} = await import("@tanstack/react-router");
const { dashboardUsageHref } = await import("./dashboardUsageHref");
const { redirectToDashboardUsage } = await import("./redirectToDashboardUsage");

afterEach(cleanup);

describe("dashboardUsageHref", () => {
	test("moves every old Usage link under /usage, keeping the rest", () => {
		expect(dashboardUsageHref("/settings/usage")).toBe("/usage");
		expect(dashboardUsageHref("/settings/usage/")).toBe("/usage/");
		expect(dashboardUsageHref("/settings/usage?workspaceId=w1")).toBe(
			"/usage?workspaceId=w1",
		);
		expect(dashboardUsageHref("/settings/usage/resources")).toBe(
			"/usage/resources",
		);
		expect(dashboardUsageHref("/settings/usage/model/claude%2Fopus#top")).toBe(
			"/usage/model/claude%2Fopus#top",
		);
		expect(dashboardUsageHref("/settings/account")).toBe("/settings/account");
	});
});

describe("redirectToDashboardUsage", () => {
	test("a deep link to an old Usage route lands on the new one", async () => {
		const rootRoute = createRootRoute();
		const oldModel = createRoute({
			getParentRoute: () => rootRoute,
			path: "settings/usage/model/$modelKey",
			beforeLoad: redirectToDashboardUsage,
		});
		const newModel = createRoute({
			getParentRoute: () => rootRoute,
			path: "usage/model/$modelKey",
			component: () => {
				const { modelKey } = newModel.useParams();
				return <div>model {modelKey}</div>;
			},
		});
		const router = createRouter({
			routeTree: rootRoute.addChildren([oldModel, newModel]),
			history: createMemoryHistory({
				initialEntries: ["/settings/usage/model/claude%20opus?range=7d"],
			}),
		});
		const view = render(<RouterProvider router={router as never} />);
		await act(() => router.load());
		await view.findByText("model claude opus");
		expect(router.state.location.pathname).toBe("/usage/model/claude opus");
		expect(router.state.location.search).toEqual({ range: "7d" });
	});
});
