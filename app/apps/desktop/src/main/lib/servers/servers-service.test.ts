import { describe, expect, test } from "bun:test";
import { EventEmitter } from "node:events";
import { PassThrough } from "node:stream";
import {
	createServersService,
	isSafeSshAlias,
	sshReadingArgs,
} from "./servers-service";

function fakeSsh(result: { code: number; stdout?: string; stderr?: string }) {
	const calls: { args: string[]; stdin: string }[] = [];
	const spawn = (_command: string, args: string[]) => {
		const child = new EventEmitter() as EventEmitter & {
			stdin: PassThrough;
			stdout: PassThrough;
			stderr: PassThrough;
			kill: () => void;
		};
		child.stdin = new PassThrough();
		child.stdout = new PassThrough();
		child.stderr = new PassThrough();
		child.kill = () => {};
		let stdin = "";
		child.stdin.on("data", (chunk) => {
			stdin += String(chunk);
		});
		child.stdin.on("finish", () => {
			calls.push({ args, stdin });
			child.stdout.end(result.stdout ?? "");
			child.stderr.end(result.stderr ?? "");
			setTimeout(() => child.emit("close", result.code), 0);
		});
		return child;
	};
	return { spawn, calls };
}

describe("sshReadingArgs", () => {
	test("never prompts, checks host keys strictly and reuses one connection", () => {
		const args = sshReadingArgs("vps-prod", "/Users/me/.organon/ssh");
		expect(args).toContain("BatchMode=yes");
		expect(args).toContain("StrictHostKeyChecking=yes");
		expect(args).toContain("ControlMaster=auto");
		expect(args).toContain("ControlPath=/Users/me/.organon/ssh/%C");
		expect(args.slice(-3)).toEqual(["--", "vps-prod", "sh -s"]);
	});
});

describe("isSafeSshAlias", () => {
	test("accepts host aliases and refuses anything ssh would read as an option", () => {
		expect(isSafeSshAlias("vps-prod.example_1")).toBe(true);
		expect(isSafeSshAlias("-oProxyCommand=sh")).toBe(false);
		expect(isSafeSshAlias("a b")).toBe(false);
		expect(isSafeSshAlias("a;rm")).toBe(false);
	});
});

describe("host name", () => {
	test("asks ssh -G for the address an alias resolves to, without connecting", async () => {
		const ssh = fakeSsh({
			code: 0,
			stdout: "user root\nhostname 103.10.20.30\nport 22\n",
		});
		const service = createServersService({
			spawn: ssh.spawn as never,
			controlDir: () => "/tmp/c",
			readConfig: async () => "",
		});
		expect(await service.hostName("doa-sas")).toBe("103.10.20.30");
		expect(ssh.calls[0]?.args).toEqual(["-G", "--", "doa-sas"]);
	});

	test("gives nothing for an unsafe alias or a failed lookup", async () => {
		const ssh = fakeSsh({ code: 255, stdout: "" });
		const service = createServersService({
			spawn: ssh.spawn as never,
			controlDir: () => "/tmp/c",
			readConfig: async () => "",
		});
		expect(await service.hostName("-oProxyCommand=sh")).toBeNull();
		expect(await service.hostName("down")).toBeNull();
	});
});

describe("servers service", () => {
	test("reads a server with the script on stdin", async () => {
		const ssh = fakeSsh({ code: 0, stdout: "@@hostname\nbox\n" });
		const service = createServersService({
			spawn: ssh.spawn as never,
			controlDir: () => "/tmp/x",
			readConfig: async () => "",
		});
		const result = await service.read("vps-prod");
		expect(result).toMatchObject({
			status: "ok",
			reading: { hostname: "box" },
		});
		expect(ssh.calls[0]?.stdin).toContain("@@stat1");
	});

	test("reports why a reading failed", async () => {
		const ssh = fakeSsh({
			code: 255,
			stderr: "Permission denied (publickey).",
		});
		const service = createServersService({
			spawn: ssh.spawn as never,
			controlDir: () => "/tmp/x",
			readConfig: async () => "",
		});
		expect(await service.read("vps-prod")).toEqual({
			status: "needs_key",
			message: "Permission denied (publickey).",
		});
	});

	test("refuses an alias that is not in a safe form, without running ssh", async () => {
		const ssh = fakeSsh({ code: 0 });
		const service = createServersService({
			spawn: ssh.spawn as never,
			controlDir: () => "/tmp/x",
			readConfig: async () => "",
		});
		expect((await service.read("-oProxyCommand=sh")).status).toBe("error");
		expect(ssh.calls).toHaveLength(0);
	});

	test("lists the hosts of ~/.ssh/config", async () => {
		const service = createServersService({
			spawn: fakeSsh({ code: 0 }).spawn as never,
			controlDir: () => "/tmp/x",
			readConfig: async () =>
				"Host *\nHost vps-prod db-1\nHost github.com gitlab.com\n",
		});
		// Git hosting is reached over SSH too, but it is not a server to watch.
		expect(await service.list()).toEqual(["vps-prod", "db-1"]);
	});
});
