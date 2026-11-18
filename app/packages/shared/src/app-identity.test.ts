import { describe, expect, test } from "bun:test";

const ROOT_DOMAIN_VARS = [
	"NEXT_PUBLIC_ROOT_DOMAIN",
	"EXPO_PUBLIC_ROOT_DOMAIN",
	"NEXT_PUBLIC_MARKETING_URL",
	"NEXT_PUBLIC_DOCS_URL",
];

function loadConstants(overrides: Record<string, string> = {}) {
	const env: Record<string, string | undefined> = { ...process.env };
	for (const key of ROOT_DOMAIN_VARS) delete env[key];
	const script = `
		const { CANONICAL_URLS, COMPANY } = await import("./constants.ts");
		console.log(JSON.stringify({ CANONICAL_URLS, COMPANY }));
	`;
	const result = Bun.spawnSync(["bun", "-e", script], {
		cwd: import.meta.dir,
		env: { ...env, ...overrides },
	});
	if (result.exitCode !== 0) throw new Error(result.stderr.toString());
	return JSON.parse(result.stdout.toString());
}

describe("root-domain constants", () => {
	test("point at this machine and the project repository by default", () => {
		const { CANONICAL_URLS, COMPANY } = loadConstants();
		expect(CANONICAL_URLS).toEqual({
			MARKETING: "https://github.com/viko-nexus/organon",
			API: "http://127.0.0.1:4890",
			APP: "http://127.0.0.1:4890",
			DOCS: "https://github.com/viko-nexus/organon/tree/main/docs",
		});
		expect(COMPANY).toMatchObject({
			NAME: "Organon",
			DOMAIN: "organon.localhost",
			EMAIL_DOMAIN: "@organon.localhost",
			MARKETING_URL: "https://github.com/viko-nexus/organon",
			DOCS_URL: "https://github.com/viko-nexus/organon/tree/main/docs",
			TERMS_URL: "https://github.com/viko-nexus/organon/terms",
			SUPPORT_EMAIL: "support@organon.localhost",
			STATUS_URL: "https://github.com/viko-nexus/organon",
		});
	});

	test("name no Paradev or Superset host", () => {
		const text = JSON.stringify(loadConstants());
		expect(text).not.toMatch(/paradev\.com|superset\.sh/);
	});

	test("NEXT_PUBLIC_ROOT_DOMAIN changes emails only, not the canonical URLs", () => {
		const { CANONICAL_URLS, COMPANY } = loadConstants({
			NEXT_PUBLIC_ROOT_DOMAIN: "example.org",
		});
		expect(CANONICAL_URLS.API).toBe("http://127.0.0.1:4890");
		expect(COMPANY.MAIL_TO).toBe("mailto:support@example.org");
	});
});
