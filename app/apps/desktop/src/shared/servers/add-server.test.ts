import { describe, expect, test } from "bun:test";
import {
	hostBlock,
	newServerProblems,
	parseManagedHosts,
	removeHostBlock,
	sshCopyIdCommand,
	withOrganonInclude,
} from "./add-server";

describe("newServerProblems", () => {
	test("accepts a plain server", () => {
		expect(
			newServerProblems(
				{ alias: "my-vps", hostName: "203.0.113.10", user: "deploy", port: 22 },
				["forecastinn"],
			),
		).toEqual({});
	});

	test("refuses an alias that is taken, in any case", () => {
		expect(
			newServerProblems({ alias: "ForecastInn", hostName: "a.example.com" }, [
				"forecastinn",
			]),
		).toEqual({ alias: "alias_taken" });
	});

	test("refuses values that could add ssh options or config lines", () => {
		expect(
			newServerProblems(
				{
					alias: "-oProxyCommand=sh",
					hostName: "a.com\n  ProxyCommand sh",
					user: "root pass",
					port: 70000,
					identityFile: "../id_rsa",
				},
				[],
			),
		).toEqual({
			alias: "alias_invalid",
			hostName: "host_invalid",
			user: "user_invalid",
			port: "port_invalid",
			identityFile: "key_invalid",
		});
	});

	test("accepts an IPv6 address and a key in ~/.ssh", () => {
		expect(
			newServerProblems(
				{
					alias: "v6",
					hostName: "2001:db8::1",
					identityFile: "~/.ssh/id_ed25519",
				},
				[],
			),
		).toEqual({});
	});
});

describe("hostBlock", () => {
	test("writes only the lines that were given", () => {
		expect(hostBlock({ alias: "a", hostName: "a.example.com" })).toBe(
			"# Added by Organon\nHost a\n  HostName a.example.com\n",
		);
	});

	test("writes the user, a port other than 22 and the key", () => {
		expect(
			hostBlock({
				alias: "b",
				hostName: "203.0.113.10",
				user: "deploy",
				port: 2222,
				identityFile: "~/.ssh/work",
			}),
		).toBe(
			"# Added by Organon\nHost b\n  HostName 203.0.113.10\n  User deploy\n  Port 2222\n  IdentityFile ~/.ssh/work\n  IdentitiesOnly yes\n",
		);
	});
});

describe("withOrganonInclude", () => {
	test("puts the Include line first, above every Host", () => {
		expect(withOrganonInclude("Host *\n  User root\n")).toBe(
			"Include ~/.ssh/config.d/organon\n\nHost *\n  User root\n",
		);
	});

	test("starts an empty config with the Include line", () => {
		expect(withOrganonInclude("")).toBe("Include ~/.ssh/config.d/organon\n");
	});

	test("changes nothing when the line is there", () => {
		expect(
			withOrganonInclude("include config.d/organon\nHost a\n  HostName a\n"),
		).toBeNull();
	});
});

describe("removeHostBlock", () => {
	test("removes one block and its note, keeping the others", () => {
		const text = `${hostBlock({ alias: "a", hostName: "a.com" })}\n${hostBlock({ alias: "b", hostName: "b.com" })}`;
		expect(removeHostBlock(text, "a")).toBe(
			hostBlock({ alias: "b", hostName: "b.com" }),
		);
		expect(removeHostBlock(text, "b")).toBe(
			hostBlock({ alias: "a", hostName: "a.com" }),
		);
	});
});

describe("parseManagedHosts", () => {
	test("reads each alias and its key", () => {
		const text = `${hostBlock({ alias: "a", hostName: "a.com" })}\n${hostBlock({ alias: "b", hostName: "b.com", identityFile: "~/.ssh/work" })}`;
		expect(parseManagedHosts(text)).toEqual([
			{ alias: "a", identityFile: null },
			{ alias: "b", identityFile: "~/.ssh/work" },
		]);
	});
});

describe("sshCopyIdCommand", () => {
	test("installs the default keys, or the chosen one", () => {
		expect(sshCopyIdCommand("my-vps", null)).toBe("ssh-copy-id -- 'my-vps'");
		expect(sshCopyIdCommand("my-vps", "~/.ssh/work")).toBe(
			"ssh-copy-id -i ~/.ssh/work.pub -- 'my-vps'",
		);
	});

	test("refuses an unsafe alias or key", () => {
		expect(sshCopyIdCommand("-oProxyCommand=sh", null)).toBeNull();
		expect(sshCopyIdCommand("ok", "~/.ssh/$(rm -rf ~)")).toBeNull();
	});
});
