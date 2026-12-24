import { describe, expect, it } from "bun:test";
import { layerPageForPath } from "./layerPage";

describe("layerPageForPath", () => {
	it("maps each layer route, nested routes included", () => {
		expect(layerPageForPath("/pull-requests")).toBe("pullRequests");
		expect(layerPageForPath("/pull-requests/42")).toBe("pullRequests");
		expect(layerPageForPath("/messages")).toBe("messages");
		expect(layerPageForPath("/v2-workspaces")).toBe("workspaces");
		expect(layerPageForPath("/mail")).toBe("mail");
		expect(layerPageForPath("/servers/")).toBe("servers");
		expect(layerPageForPath("/usage")).toBe("usage");
		expect(layerPageForPath("/usage/model/claude")).toBe("usage");
	});

	it("leaves the workspace and every other route alone", () => {
		expect(layerPageForPath("/v2-workspace/abc")).toBeNull();
		expect(layerPageForPath("/automations")).toBeNull();
		expect(layerPageForPath("/settings/usage")).toBeNull();
		expect(layerPageForPath("/usages")).toBeNull();
		expect(layerPageForPath("/mailbox")).toBeNull();
		expect(layerPageForPath("/constructor")).toBeNull();
		expect(layerPageForPath("/")).toBeNull();
		expect(layerPageForPath("")).toBeNull();
	});
});
