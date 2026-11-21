import { describe, expect, test } from "bun:test";
import {
	classifySshFailure,
	normalizeServersSettings,
	parseServerReading,
	parseSshConfigHosts,
	parseSshConfigIncludes,
	sshTerminalCommand,
} from "./index";

describe("parseSshConfigHosts", () => {
	test("lists each named host once, in order, without patterns", () => {
		const text = `
# comment
Host *
  ServerAliveInterval 30
Host vps-prod db-1
  HostName 10.0.0.1
host  vps-dev
Host *.internal !bastion
Host db-1
Match host foo
  User x
`;
		expect(parseSshConfigHosts(text)).toEqual(["vps-prod", "db-1", "vps-dev"]);
	});

	test("reads Include lines", () => {
		expect(
			parseSshConfigIncludes("Include ~/.ssh/conf.d/*\ninclude extra.conf\n"),
		).toEqual(["~/.ssh/conf.d/*", "extra.conf"]);
	});
});

const READING = `@@uptime
3542.21 6800.11
@@stat1
cpu  1000 0 500 8000 500 0 0 0 0 0
@@stat2
cpu  1060 0 530 8100 510 0 0 0 0 0
@@cpus
4
@@meminfo
MemTotal:        4000000 kB
MemAvailable:    1000000 kB
SwapTotal:       2000000 kB
SwapFree:        1500000 kB
@@loadavg
0.42 0.30 0.25 1/234 5678
@@df
Filesystem     Type     1024-blocks     Used Available Capacity Mounted on
/dev/vda1      ext4        41152736 16461096  22573576      43% /
tmpfs          tmpfs         400000        0    400000       0% /run
overlay        overlay     41152736 16461096  22573576      43% /var/lib/docker/overlay2/x/merged
/dev/vda1      ext4        41152736 16461096  22573576      43% /home
/dev/vdb       xfs        104857600 94371840  10485760      90% /data
@@hostname
vps-prod-1
@@os
Ubuntu 24.04.1 LTS
`;

describe("parseServerReading", () => {
	test("turns one reading into health figures", () => {
		const reading = parseServerReading(READING);
		expect(reading.hostname).toBe("vps-prod-1");
		expect(reading.os).toBe("Ubuntu 24.04.1 LTS");
		expect(reading.uptimeSeconds).toBe(3542);
		expect(reading.cpuCount).toBe(4);
		// busy grew 90 of a total that grew 200 (idle + iowait grew 110).
		expect(reading.cpuPercent).toBe(45);
		expect(reading.memory).toEqual({
			totalKb: 4000000,
			usedKb: 3000000,
			percent: 75,
		});
		expect(reading.swap).toEqual({
			totalKb: 2000000,
			usedKb: 500000,
			percent: 25,
		});
		expect(reading.load).toEqual([0.42, 0.3, 0.25]);
	});

	test("keeps real filesystems only, one mount per device", () => {
		expect(parseServerReading(READING).disks).toEqual([
			{
				mount: "/",
				type: "ext4",
				sizeKb: 41152736,
				usedKb: 16461096,
				percent: 42,
			},
			{
				mount: "/data",
				type: "xfs",
				sizeKb: 104857600,
				usedKb: 94371840,
				percent: 90,
			},
		]);
	});

	test("leaves out what the server did not report", () => {
		const reading = parseServerReading("@@hostname\nbox\n");
		expect(reading.cpuPercent).toBeNull();
		expect(reading.memory).toBeNull();
		expect(reading.swap).toBeNull();
		expect(reading.disks).toEqual([]);
		expect(reading.load).toBeNull();
	});
});

describe("classifySshFailure", () => {
	test("names the SSH failures the owner can act on", () => {
		expect(
			classifySshFailure(255, "user@host: Permission denied (publickey)."),
		).toBe("needs_key");
		expect(
			classifySshFailure(
				255,
				"No ED25519 host key is known for x and you have requested strict checking.\r\nHost key verification failed.",
			),
		).toBe("host_key_unknown");
		expect(
			classifySshFailure(
				255,
				"@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@\nHost key verification failed.",
			),
		).toBe("host_key_changed");
		expect(
			classifySshFailure(
				255,
				"ssh: connect to host x port 22: Operation timed out",
			),
		).toBe("unreachable");
		expect(
			classifySshFailure(
				255,
				"ssh: Could not resolve hostname x: nodename nor servname provided",
			),
		).toBe("unreachable");
		expect(classifySshFailure(1, "sh: 1: something odd")).toBe("error");
	});
});

describe("normalizeServersSettings", () => {
	test("is off until the owner turns it on, and shows in the sidebar once on", () => {
		expect(normalizeServersSettings(undefined)).toEqual({
			enabled: false,
			showInSidebar: true,
			hidden: [],
		});
		expect(
			normalizeServersSettings({
				enabled: true,
				showInSidebar: false,
				hidden: ["a", 3, "a"],
			}),
		).toEqual({ enabled: true, showInSidebar: false, hidden: ["a"] });
	});
});

describe("sshTerminalCommand", () => {
	test("opens the host alias in Organon's terminal, and nothing else", () => {
		expect(sshTerminalCommand("vps-prod")).toBe("ssh -- 'vps-prod'");
		expect(sshTerminalCommand("-oProxyCommand=sh")).toBeNull();
		expect(sshTerminalCommand("a'; rm -rf ~")).toBeNull();
	});
});
