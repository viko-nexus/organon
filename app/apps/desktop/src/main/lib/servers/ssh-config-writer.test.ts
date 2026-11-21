import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
	mkdtemp,
	readdir,
	readFile,
	rm,
	stat,
	writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createSshConfigWriter } from "./ssh-config-writer";

let sshDir = "";
beforeEach(async () => {
	sshDir = join(await mkdtemp(join(tmpdir(), "organon-ssh-")), ".ssh");
});
afterEach(async () => {
	await rm(join(sshDir, ".."), { recursive: true, force: true });
});

function writer(aliases: string[] = []) {
	return createSshConfigWriter({
		sshDir,
		listAliases: async () => aliases,
		now: () => new Date(2026, 10, 22, 9, 5, 7),
	});
}

describe("createSshConfigWriter", () => {
	test("starts a config with the Include line when there is none", async () => {
		const result = await writer().add({
			alias: "a",
			hostName: "a.example.com",
		});
		expect(result.backupPath).toBeNull();
		expect(await readFile(join(sshDir, "config"), "utf8")).toBe(
			"Include ~/.ssh/config.d/organon\n",
		);
		expect(await readFile(join(sshDir, "config.d", "organon"), "utf8")).toBe(
			"# Added by Organon\nHost a\n  HostName a.example.com\n",
		);
		expect((await stat(join(sshDir, "config.d", "organon"))).mode & 0o777).toBe(
			0o600,
		);
	});

	test("backs up the owner's config once, then puts the Include line first", async () => {
		await writer().add({ alias: "seed", hostName: "seed.com" });
		await rm(join(sshDir, "config"));
		await writeFile(join(sshDir, "config"), "Host *\n  User root\n");
		const first = await writer().add({ alias: "a", hostName: "a.com" });
		expect(first.backupPath).toBe(
			join(sshDir, "config.organon-backup-20261122-090507"),
		);
		expect(await readFile(first.backupPath ?? "", "utf8")).toBe(
			"Host *\n  User root\n",
		);
		expect(await readFile(join(sshDir, "config"), "utf8")).toBe(
			"Include ~/.ssh/config.d/organon\n\nHost *\n  User root\n",
		);
		const second = await writer().add({ alias: "b", hostName: "b.com" });
		expect(second.backupPath).toBeNull();
		expect(
			(await readdir(sshDir)).filter((name) => name.includes("backup")),
		).toHaveLength(1);
	});

	test("refuses a taken alias or a key that is not there", async () => {
		await expect(
			writer(["taken"]).add({ alias: "taken", hostName: "a.com" }),
		).rejects.toMatchObject({ problem: "alias_taken" });
		await expect(
			writer().add({
				alias: "a",
				hostName: "a.com",
				identityFile: "~/.ssh/missing",
			}),
		).rejects.toMatchObject({ problem: "key_invalid" });
	});

	test("lists key pairs and removes only Organon's own servers", async () => {
		const w = writer();
		await w.add({ alias: "a", hostName: "a.com" });
		await writeFile(join(sshDir, "id_ed25519"), "private");
		await writeFile(join(sshDir, "id_ed25519.pub"), "public");
		await writeFile(join(sshDir, "lonely"), "no pub");
		expect(await w.keys()).toEqual(["~/.ssh/id_ed25519"]);
		await w.add({
			alias: "b",
			hostName: "b.com",
			identityFile: "~/.ssh/id_ed25519",
		});
		expect(await w.managed()).toEqual([
			{ alias: "a", identityFile: null },
			{ alias: "b", identityFile: "~/.ssh/id_ed25519" },
		]);
		await w.remove("a");
		expect(await w.managed()).toEqual([
			{ alias: "b", identityFile: "~/.ssh/id_ed25519" },
		]);
		await expect(w.remove("not-ours")).rejects.toMatchObject({
			problem: "alias_invalid",
		});
	});
});
