import { describe, expect, it } from "bun:test";
import type { DashboardSidebarPort } from "../../hooks/useDashboardSidebarPortsData";
import { formatPortRowLabel } from "./formatPortRowLabel";

const remote: DashboardSidebarPort = {
	port: 3000,
	pid: 1,
	processName: "node",
	terminalId: "t1",
	workspaceId: "ws",
	detectedAt: 0,
	address: "127.0.0.1",
	label: null,
	hostId: "h",
	hostType: "remote-device",
	hostUrl: "http://127.0.0.1:4890/hosts/org:m",
};

describe("formatPortRowLabel", () => {
	it("local port", () => {
		expect(
			formatPortRowLabel({
				port: { ...remote, hostType: "local-device" },
			}),
		).toEqual({ text: "localhost:3000" });
	});
	it("remote", () => {
		expect(formatPortRowLabel({ port: remote })).toEqual({
			text: "3000 · remote",
		});
	});
});
