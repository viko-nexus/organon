import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
	classifySshFailure,
	isContainerFailing,
	normalizeServersSettings,
	parseServerReading,
	parseSshConfigHosts,
	parseSshConfigIncludes,
	SERVER_READING_SCRIPT,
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
				availableKb: 22573576,
				percent: 42,
			},
			{
				mount: "/data",
				type: "xfs",
				sizeKb: 104857600,
				usedKb: 94371840,
				availableKb: 10485760,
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
			alerts: true,
		});
		expect(
			normalizeServersSettings({
				enabled: true,
				showInSidebar: false,
				hidden: ["a", 3, "a"],
				alerts: false,
			}),
		).toEqual({
			enabled: true,
			showInSidebar: false,
			hidden: ["a"],
			alerts: false,
		});
	});
});

describe("sshTerminalCommand", () => {
	test("opens the host alias in Organon's terminal, and nothing else", () => {
		expect(sshTerminalCommand("vps-prod")).toBe("ssh -- 'vps-prod'");
		expect(sshTerminalCommand("-oProxyCommand=sh")).toBeNull();
		expect(sshTerminalCommand("a'; rm -rf ~")).toBeNull();
	});
});

describe("containers in a reading", () => {
	const withDocker = (body: string) => `${READING}@@docker\n${body}`;

	test("reads each container's state and health from docker ps", () => {
		const reading = parseServerReading(
			withDocker(
				[
					"api\tghcr.io/acme/api:1.2\tUp 3 weeks (healthy)",
					"worker\tacme/worker\tUp 2 days (unhealthy)",
					"web\tnginx:1.27\tUp 5 hours",
					"migrate\tacme/api:1.2\tExited (0) 2 weeks ago",
					"cron\tacme/cron\tExited (137) 3 days ago",
					"queue\tredis:7\tRestarting (1) 4 seconds ago",
					"boot\tacme/boot\tUp About a minute (health: starting)",
					"@@dockerexit",
					"0",
				].join("\n"),
			),
		);
		expect(reading.containers).toEqual({
			state: "ok",
			items: [
				{
					name: "api",
					image: "ghcr.io/acme/api:1.2",
					state: "running",
					health: "healthy",
					exitCode: null,
					status: "Up 3 weeks (healthy)",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "worker",
					image: "acme/worker",
					state: "running",
					health: "unhealthy",
					exitCode: null,
					status: "Up 2 days (unhealthy)",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "web",
					image: "nginx:1.27",
					state: "running",
					health: null,
					exitCode: null,
					status: "Up 5 hours",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "migrate",
					image: "acme/api:1.2",
					state: "exited",
					health: null,
					exitCode: 0,
					status: "Exited (0) 2 weeks ago",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "cron",
					image: "acme/cron",
					state: "exited",
					health: null,
					exitCode: 137,
					status: "Exited (137) 3 days ago",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "queue",
					image: "redis:7",
					state: "restarting",
					health: null,
					exitCode: null,
					status: "Restarting (1) 4 seconds ago",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
				{
					name: "boot",
					image: "acme/boot",
					state: "running",
					health: "starting",
					exitCode: null,
					status: "Up About a minute (health: starting)",
					restartedRecently: false,
					restartCount: null,
					startedAt: null,
				},
			],
		});
	});

	test("marks a running container that restarted in the last two minutes", () => {
		const items = parseServerReading(
			withDocker(
				[
					"logstash\telastic/logstash\tUp 10 seconds (health: starting)\t3 weeks ago",
					"boot\tacme/boot\tUp About a minute (health: starting)\t2 hours ago",
					"fresh\tacme/app\tUp 30 seconds\t31 seconds ago",
					"steady\tacme/app\tUp 3 weeks\t3 weeks ago",
					"done\tacme/job\tExited (1) 5 seconds ago\t2 days ago",
					"legacy\tacme/app\tUp 2 seconds",
					"held\tacme/app\tUp 5 seconds (Paused)\t2 days ago",
					"@@dockerexit",
					"0",
				].join("\n"),
			),
		).containers;
		if (items?.state !== "ok") throw new Error("no containers");
		expect(
			items.items.map((item) => [item.name, item.restartedRecently]),
		).toEqual([
			["logstash", true],
			["boot", true],
			["fresh", false],
			["steady", false],
			["done", false],
			["legacy", false],
			["held", false],
		]);
	});

	test("reads Docker's restart count, and a fresh start with none is a manual restart", () => {
		const items = parseServerReading(
			withDocker(
				[
					"api\tacme/api\tUp 10 seconds\t3 weeks ago",
					"ls\telastic/logstash\tUp 10 seconds (health: starting)\t13 months ago",
					"old\tacme/old\tUp 2 days\t2 weeks ago",
					"@@dockerexit",
					"0",
					"@@dockerrestarts",
					"/api\t0\t2026-11-22T10:00:00.1Z",
					"/ls\t41\t2026-11-22T10:01:00.2Z",
					"/old\t3\t2026-11-20T10:00:00.3Z",
				].join("\n"),
			),
		).containers;
		if (items?.state !== "ok") throw new Error("no containers");
		expect(
			items.items.map((item) => [
				item.name,
				item.restartCount,
				item.startedAt,
				item.restartedRecently,
			]),
		).toEqual([
			["api", 0, "2026-11-22T10:00:00.1Z", false],
			["ls", 41, "2026-11-22T10:01:00.2Z", true],
			["old", 3, "2026-11-20T10:00:00.3Z", false],
		]);
	});

	test("the reading script ends with success when there is nothing to inspect or inspect fails", () => {
		const bin = mkdtempSync(join(tmpdir(), "organon-reading-"));
		try {
			writeFileSync(join(bin, "timeout"), '#!/bin/sh\nshift\nexec "$@"\n', {
				mode: 0o755,
			});
			for (const [ids, inspectExit] of [
				["", 0],
				["api\\tacme/api\\tUp 1 day\\t2 days ago\\n", 1],
			] as const) {
				writeFileSync(
					join(bin, "docker"),
					`#!/bin/sh\ncase "$1 $2" in\n"ps -a") printf "${ids}" ;;\ninspect*) exit ${inspectExit} ;;\nesac\n`,
					{ mode: 0o755 },
				);
				const result = spawnSync("sh", ["-s"], {
					input: SERVER_READING_SCRIPT.replace("sleep 1", ""),
					env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
					encoding: "utf8",
				});
				expect(result.status).toBe(0);
				expect(result.stdout).toContain("@@dockerrestarts");
			}
		} finally {
			rmSync(bin, { recursive: true, force: true });
		}
	});

	test("does not mark containers that started with the server", () => {
		const items = parseServerReading(
			READING.replace("3542.21 6800.11", "40.5 70.2") +
				"@@docker\napi\tacme/api\tUp 20 seconds\t3 weeks ago\n@@dockerexit\n0",
		).containers;
		if (items?.state !== "ok") throw new Error("no containers");
		expect(items.items[0]?.restartedRecently).toBe(false);
	});

	test("counts unhealthy, restarting and just restarted containers as failing", () => {
		const base = {
			name: "api",
			image: "acme/api",
			state: "running",
			health: null,
			exitCode: null,
			status: "Up 3 weeks",
			restartedRecently: false,
			restartCount: null,
			startedAt: null,
		} as const;
		expect(isContainerFailing(base)).toBe(false);
		expect(isContainerFailing({ ...base, health: "starting" })).toBe(false);
		expect(isContainerFailing({ ...base, health: "unhealthy" })).toBe(true);
		expect(isContainerFailing({ ...base, state: "restarting" })).toBe(true);
		expect(isContainerFailing({ ...base, restartedRecently: true })).toBe(true);
	});

	test("an empty list is no containers", () => {
		expect(
			parseServerReading(withDocker("@@dockerexit\n0")).containers,
		).toEqual({ state: "ok", items: [] });
	});

	test("tells apart no Docker, no permission and no answer", () => {
		expect(
			parseServerReading(`${READING}@@docker\n@@nodocker\n`).containers,
		).toEqual({ state: "absent" });
		expect(
			parseServerReading(
				withDocker(
					"permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock\n@@dockerexit\n1",
				),
			).containers,
		).toMatchObject({ state: "denied" });
		expect(
			parseServerReading(
				withDocker(
					"Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?\n@@dockerexit\n1",
				),
			).containers,
		).toMatchObject({ state: "unavailable" });
		expect(
			parseServerReading(withDocker("@@dockerexit\n124")).containers,
		).toEqual({
			state: "unavailable",
			message: "docker ps did not answer in time",
		});
	});

	test("a reading without the Docker part has no container data", () => {
		expect(parseServerReading(READING).containers).toBeNull();
	});
});

describe("web servers in a reading", () => {
	test("lists the loaded web server units with their state", () => {
		const reading = parseServerReading(
			`${READING}@@web\nnginx active\ncaddy failed\n`,
		);
		expect(reading.webServices).toEqual([
			{ name: "nginx", state: "active" },
			{ name: "caddy", state: "failed" },
		]);
	});

	test("an empty part is no web server unit; a missing part is unknown", () => {
		expect(parseServerReading(`${READING}@@web\n`).webServices).toEqual([]);
		expect(parseServerReading(READING).webServices).toBeNull();
	});
});
