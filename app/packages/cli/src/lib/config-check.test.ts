import { afterAll, describe, expect, it } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkConfig, checkConfigFile } from "./config-check";

const PATH = "/home/user/.organon/config.json";

const check = (config: unknown) => checkConfig(JSON.stringify(config), PATH);

describe("checkConfig", () => {
	it("reports a missing file as valid but not logged in, with no issues", () => {
		expect(checkConfig(undefined, PATH)).toEqual({
			path: PATH,
			exists: false,
			valid: true,
			loggedIn: false,
			issues: [],
		});
	});

	it("reports invalid JSON as a single error", () => {
		const result = checkConfig("{not json", PATH);
		expect(result.exists).toBe(true);
		expect(result.valid).toBe(false);
		expect(result.loggedIn).toBe(false);
		expect(result.issues).toHaveLength(1);
		expect(result.issues[0]?.severity).toBe("error");
		expect(result.issues[0]?.message).toStartWith("Invalid JSON: ");
	});

	it("rejects a non-object top level", () => {
		expect(check([1, 2, 3]).issues).toEqual([
			{ severity: "error", message: "Top-level value must be a JSON object" },
		]);
		expect(check([1, 2, 3]).valid).toBe(false);
	});

	it("rejects whitespace-only credentials, which resolveAuth trims to nothing", () => {
		expect(check({ apiKey: "   " }).valid).toBe(false);
		expect(check({ apiKey: "   " }).loggedIn).toBe(false);
	});

	it("accepts an apiKey with the expected prefix", () => {
		const result = check({ apiKey: "sk_live_abc123" });
		expect(result.valid).toBe(true);
		expect(result.loggedIn).toBe(true);
		expect(result.issues).toEqual([]);
	});

	it("warns on an apiKey without the expected prefix", () => {
		const result = check({ apiKey: "abc123" });
		expect(result.valid).toBe(true);
		expect(result.loggedIn).toBe(true);
		expect(result.issues).toEqual([
			{
				severity: "warning",
				message:
					"`apiKey` does not look like a Organon API key (expected an sk_ prefix)",
			},
		]);
	});

	it("errors on an empty apiKey", () => {
		const result = check({ apiKey: "" });
		expect(result.valid).toBe(false);
		expect(result.loggedIn).toBe(false);
	});

	it("errors on a non-string organizationId", () => {
		const result = check({ apiKey: "sk_x", organizationId: 12 });
		expect(result.valid).toBe(false);
		expect(result.issues).toEqual([
			{
				severity: "error",
				message: "`organizationId` must be a non-empty string",
			},
		]);
	});

	it("warns on unknown top-level keys instead of erroring", () => {
		const result = check({ apiKey: "sk_x", futureField: true });
		expect(result.valid).toBe(true);
		expect(result.issues).toEqual([
			{
				severity: "warning",
				message: 'Unknown key "futureField" (this CLI version ignores it)',
			},
		]);
	});

	it("does not treat inherited object keys as known", () => {
		const result = check({ apiKey: "sk_x", constructor: 1, toString: 2 });
		expect(result.valid).toBe(true);
		expect(result.issues.map((i) => i.message)).toEqual([
			'Unknown key "constructor" (this CLI version ignores it)',
			'Unknown key "toString" (this CLI version ignores it)',
		]);
	});

	it("warns not-logged-in on a valid but empty object", () => {
		const result = check({});
		expect(result.valid).toBe(true);
		expect(result.loggedIn).toBe(false);
		expect(result.issues).toEqual([
			{
				severity: "warning",
				message: "No `apiKey`: this file holds no login",
			},
		]);
	});
});

describe("checkConfigFile", () => {
	const dir = mkdtempSync(join(tmpdir(), "organon-config-check-"));
	afterAll(() => rmSync(dir, { recursive: true, force: true }));

	it("treats a missing file as not existing", () => {
		const path = join(dir, "missing.json");
		expect(checkConfigFile(path)).toEqual({
			path,
			exists: false,
			valid: true,
			loggedIn: false,
			issues: [],
		});
	});

	it("checks the file's contents", () => {
		const path = join(dir, "config.json");
		writeFileSync(path, JSON.stringify({ apiKey: "sk_live_x" }));
		const result = checkConfigFile(path);
		expect(result.exists).toBe(true);
		expect(result.valid).toBe(true);
		expect(result.loggedIn).toBe(true);
	});

	it("reports a file it cannot read as an error rather than throwing", () => {
		const path = join(dir, "a-directory");
		mkdirSync(path);
		const result = checkConfigFile(path);
		expect(result.exists).toBe(true);
		expect(result.valid).toBe(false);
		expect(result.issues).toHaveLength(1);
		expect(result.issues[0]?.severity).toBe("error");
		expect(result.issues[0]?.message).toStartWith("Could not read the file: ");
	});
});
