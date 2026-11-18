import { describe, expect, test } from "bun:test";
import type os from "node:os";
import {
	findProviderAddress,
	ipv4InCidr,
	isScreenSharingListening,
} from "./remote-access-status";

const ipv4 = (address: string): os.NetworkInterfaceInfo => ({
	address,
	family: "IPv4",
	netmask: "255.255.255.255",
	mac: "00:00:00:00:00:00",
	internal: false,
	cidr: `${address}/32`,
});

const INTERFACES = {
	lo0: [{ ...ipv4("127.0.0.1"), internal: true }],
	en0: [ipv4("192.168.1.8")],
	utun4: [ipv4("100.111.203.63")],
	utun7: [ipv4("10.250.0.4")],
};

describe("remote access status", () => {
	test("CIDR membership", () => {
		expect(ipv4InCidr("100.111.203.63", "100.64.0.0/10")).toBe(true);
		expect(ipv4InCidr("100.128.0.1", "100.64.0.0/10")).toBe(false);
		expect(ipv4InCidr("10.250.0.4", "10.250.0.0/24")).toBe(true);
		expect(ipv4InCidr("10.250.1.4", "10.250.0.0/24")).toBe(false);
		expect(ipv4InCidr("not-an-ip", "10.250.0.0/24")).toBe(false);
	});

	test("each provider finds its own address and ignores the other's", () => {
		expect(findProviderAddress("cloudflare-mesh", INTERFACES)).toBe(
			"10.250.0.4",
		);
		expect(findProviderAddress("tailscale", INTERFACES)).toBe("100.111.203.63");
		expect(
			findProviderAddress("cloudflare-mesh", { en0: [ipv4("192.168.1.8")] }),
		).toBeNull();
	});

	test("Screen Sharing is on when something listens on port 5900", () => {
		const off = [
			"Active Internet connections (including servers)",
			"tcp4       0      0  127.0.0.1.4890         *.*                    LISTEN",
			"tcp4       0      0  192.168.1.8.59001      1.2.3.4.443            ESTABLISHED",
		].join("\n");
		const on = `${off}\ntcp6       0      0  *.5900                 *.*                    LISTEN\n`;
		expect(isScreenSharingListening(off)).toBe(false);
		expect(isScreenSharingListening(on)).toBe(true);
	});
});
