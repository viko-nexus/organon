import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildProviderKeyResolver } from "./agent-wrappers-claude-codex-opencode";

function run(env: Record<string, string>, storedKey: string | null) {
	const dir = mkdtempSync(join(tmpdir(), "provider-key-"));
	try {
		const security = join(dir, "security");
		writeFileSync(
			security,
			storedKey === null
				? "#!/bin/sh\nexit 44\n"
				: `#!/bin/sh\n[ "$5" = "$EXPECTED" ] && printf '%s\\n' '${storedKey}'\n`,
		);
		chmodSync(security, 0o755);
		const script = `${buildProviderKeyResolver(security)}printf '%s|%s' "$ANTHROPIC_AUTH_TOKEN" "$ORGANON_PROVIDER_KEY"`;
		return spawnSync("/bin/bash", ["-c", script], {
			env: { PATH: "/usr/bin:/bin", EXPECTED: "acct-1", ...env },
			encoding: "utf8",
		});
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
}

describe("buildProviderKeyResolver", () => {
	test("exports the keychain key and drops the account name", () => {
		const out = run(
			{
				ORGANON_PROVIDER_KEY: "acct-1",
				ANTHROPIC_AUTH_TOKEN: "organon-keychain",
			},
			"sk-real",
		);
		expect(out.status).toBe(0);
		expect(out.stdout).toBe("sk-real|");
	});

	test("stops the launch when the key is missing", () => {
		const out = run({ ORGANON_PROVIDER_KEY: "acct-1" }, null);
		expect(out.status).toBe(1);
		expect(out.stderr).toContain("no API key in the Keychain");
	});

	test("leaves other launches alone", () => {
		const out = run({ ANTHROPIC_AUTH_TOKEN: "own" }, "sk-real");
		expect(out.status).toBe(0);
		expect(out.stdout).toBe("own|");
	});
});
