import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createMailSecrets } from "./mail-secrets";

const dirs: string[] = [];
afterEach(() => {
	for (const dir of dirs.splice(0))
		rmSync(dir, { recursive: true, force: true });
});

function store() {
	const dir = mkdtempSync(path.join(tmpdir(), "mail-secrets-"));
	dirs.push(dir);
	const file = path.join(dir, "mail-secrets.json");
	const secrets = createMailSecrets({
		file: () => file,
		encrypt: (plain) => Buffer.from(`enc:${plain}`),
		decrypt: (data) => data.toString().replace(/^enc:/, ""),
	});
	return { secrets, file };
}

describe("createMailSecrets", () => {
	test("stores passwords encrypted and reads them back", async () => {
		const { secrets, file } = store();
		await secrets.set("a1", "app-password-1234");
		expect(readFileSync(file, "utf8")).not.toContain("app-password-1234");
		expect(await secrets.get("a1")).toBe("app-password-1234");
	});

	test("forgets a removed account and returns null for unknown ones", async () => {
		const { secrets } = store();
		await secrets.set("a1", "x");
		await secrets.delete("a1");
		expect(await secrets.get("a1")).toBeNull();
		expect(await secrets.get("nope")).toBeNull();
	});
});
