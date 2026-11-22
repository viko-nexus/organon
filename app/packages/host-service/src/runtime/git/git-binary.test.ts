import { describe, expect, test } from "bun:test";
import { execFile } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import {
	type Env,
	findDirectGit,
	type GitBinaryDeps,
	GitBinaryResolver,
	gitLaunch,
} from "./git-binary";
import { createUserSimpleGit } from "./simple-git";

const CLT = "/Library/Developer/CommandLineTools";
const CLT_GIT = `${CLT}/usr/bin/git`;
const XCODE = "/Applications/Xcode.app/Contents/Developer";
const XCODE_GIT = `${XCODE}/usr/bin/git`;
const SHIM_EXTRA = {
	SDKROOT: `${CLT}/SDKs/MacOSX.sdk`,
	CPATH: "/usr/local/include",
};
const PROBE = "-c alias.organon-env=!/usr/bin/env -0 organon-env";

interface FakeMac {
	executables?: string[];
	developerDir?: string | null;
	xcrunFind?: string | null;
	shimEnv?: Record<string, string> | null;
	directEnv?: Record<string, string> | null;
	shimStderr?: string;
}

function envOutput(env: Record<string, string>): string {
	return Object.entries(env)
		.map(([key, value]) => `${key}=${value}\0`)
		.join("");
}

function fakeDeps(mac: FakeMac = {}) {
	const state = {
		executables: mac.executables ?? ["/usr/bin/git", CLT_GIT, XCODE_GIT],
		developerDir: mac.developerDir === undefined ? CLT : mac.developerDir,
		xcrunFind: mac.xcrunFind === undefined ? CLT_GIT : mac.xcrunFind,
		existing: new Set([CLT_GIT, XCODE_GIT]),
		time: 0,
	};
	const calls: string[] = [];
	const base = { HOME: "/Users/me", GIT_PREFIX: "" };
	const deps: GitBinaryDeps = {
		platform: "darwin",
		isExecutable: async (path) => state.executables.includes(path),
		exists: (path) => state.existing.has(path),
		now: () => state.time,
		run: async (command, args) => {
			calls.push([command, ...args].join(" "));
			const answer = (out: string | null) => {
				if (out === null) throw new Error(`${command} failed`);
				return { stdout: `${out}\n`, stderr: "" };
			};
			if (command === "/usr/bin/xcode-select")
				return answer(state.developerDir);
			if (command === "/usr/bin/xcrun") return answer(state.xcrunFind);
			const viaShim = command === "/usr/bin/git";
			const env = viaShim
				? mac.shimEnv === undefined
					? { ...base, ...SHIM_EXTRA }
					: mac.shimEnv
				: mac.directEnv === undefined
					? base
					: mac.directEnv;
			if (env === null) throw new Error("probe failed");
			return {
				stdout: envOutput(env),
				stderr: viaShim ? (mac.shimStderr ?? "") : "",
			};
		},
	};
	return { deps, calls, state };
}

describe("findDirectGit", () => {
	test("finds the developer tools' git and what the shim adds to its env", async () => {
		const { deps, calls } = fakeDeps();
		expect(await findDirectGit({ PATH: "/usr/bin:/bin" }, deps)).toEqual({
			binary: CLT_GIT,
			extraEnv: SHIM_EXTRA,
			developerDir: CLT,
		});
		expect(calls).toEqual([
			"/usr/bin/xcode-select -p",
			"/usr/bin/xcrun --find git",
			`/usr/bin/git ${PROBE}`,
			`${CLT_GIT} ${PROBE}`,
		]);
	});

	test("keeps plain git when another git comes first on PATH", async () => {
		const { deps, calls } = fakeDeps({
			executables: ["/opt/homebrew/bin/git", "/usr/bin/git", CLT_GIT],
		});
		expect(
			await findDirectGit({ PATH: "/opt/homebrew/bin:/usr/bin" }, deps),
		).toBeNull();
		expect(calls).toEqual([]);
	});

	test("keeps plain git when an empty or relative PATH entry comes first, since spawn resolves it in the child's cwd", async () => {
		for (const PATH of [":/usr/bin", "/opt/none::/usr/bin", "bin:/usr/bin"]) {
			const { deps, calls } = fakeDeps();
			expect(await findDirectGit({ PATH }, deps)).toBeNull();
			expect(calls).toEqual([]);
		}
		expect(
			await findDirectGit({ PATH: "/opt/none:/usr/bin::bin" }, fakeDeps().deps),
		).not.toBeNull();
	});

	test("searches spawn's default PATH when PATH is unset", async () => {
		expect(await findDirectGit({}, fakeDeps().deps)).not.toBeNull();
	});

	test("never asks xcrun when the developer tools are missing, so no install prompt opens", async () => {
		const noTools = fakeDeps({ developerDir: null });
		expect(await findDirectGit({ PATH: "/usr/bin" }, noTools.deps)).toBeNull();
		expect(noTools.calls).toEqual(["/usr/bin/xcode-select -p"]);

		const noGitInTools = fakeDeps({ executables: ["/usr/bin/git"] });
		expect(
			await findDirectGit({ PATH: "/usr/bin" }, noGitInTools.deps),
		).toBeNull();
		expect(noGitInTools.calls).toEqual(["/usr/bin/xcode-select -p"]);
	});

	test("keeps plain git when xcrun fails or names something unusable", async () => {
		for (const xcrunFind of [null, "/usr/bin/git", "/nowhere/git", ""]) {
			const { deps } = fakeDeps({ xcrunFind });
			expect(await findDirectGit({ PATH: "/usr/bin" }, deps)).toBeNull();
		}
	});

	test("keeps plain git when the two runs cannot be made to match", async () => {
		const cases: FakeMac[] = [
			{ shimStderr: "git: error: Failed to open property list\n" },
			{ shimEnv: null },
			{ directEnv: null },
			{ shimEnv: {} },
			// The shim dropped a variable: adding variables cannot copy that.
			{ shimEnv: { HOME: "/Users/me" } },
		];
		for (const mac of cases) {
			const { deps } = fakeDeps(mac);
			expect(await findDirectGit({ PATH: "/usr/bin" }, deps)).toBeNull();
		}
	});

	test("keeps plain git while xcrun logging is on, as it writes to git's stderr", async () => {
		for (const extra of [{ xcrun_log: "1" }, { xcrun_verbose: "" }]) {
			const { deps, calls } = fakeDeps();
			expect(
				await findDirectGit({ PATH: "/usr/bin", ...extra }, deps),
			).toBeNull();
			expect(calls).toEqual([]);
		}
	});

	test("leaves other platforms alone", async () => {
		const { deps } = fakeDeps();
		expect(
			await findDirectGit({ PATH: "/usr/bin" }, { ...deps, platform: "linux" }),
		).toBeNull();
	});
});

async function settle() {
	for (let i = 0; i < 3; i++) {
		await new Promise((resolve) => setTimeout(resolve, 0));
	}
}

describe("GitBinaryResolver", () => {
	test("answers plain git at once, then the direct git with the shim's env", async () => {
		const { deps } = fakeDeps();
		const resolver = new GitBinaryResolver(deps, () => ({ PATH: "/usr/bin" }));
		expect(resolver.launch()).toEqual({ command: "git", env: undefined });
		await settle();
		expect(resolver.launch()).toEqual({
			command: CLT_GIT,
			env: { PATH: "/usr/bin", ...SHIM_EXTRA },
		});
		const env: Env = { PATH: "/usr/bin", GIT_TERMINAL_PROMPT: "0" };
		expect(resolver.launch(env)).toEqual({
			command: CLT_GIT,
			env: { ...env, ...SHIM_EXTRA },
		});
	});

	test("starts one lookup per env and keeps envs that differ apart", async () => {
		const { deps, calls } = fakeDeps();
		const resolver = new GitBinaryResolver(deps);
		resolver.launch({ PATH: "/usr/bin" });
		resolver.launch({ PATH: "/usr/bin" });
		await settle();
		expect(calls.filter((c) => c.startsWith("/usr/bin/xcrun"))).toHaveLength(1);

		const others: Env[] = [
			{ PATH: "/usr/bin", DEVELOPER_DIR: XCODE },
			{ PATH: "/usr/bin", SDKROOT: "/x" },
			{ PATH: "" },
			{},
		];
		for (const env of others) {
			expect(resolver.launch(env).command).toBe("git");
		}
		await settle();
		// Unset and empty PATH differ: an empty PATH finds no git at all.
		expect(resolver.launch({}).command).toBe(CLT_GIT);
		expect(resolver.launch({ PATH: "" }).command).toBe("git");
	});

	test("falls back to plain git once the direct git is gone", async () => {
		const { deps, state } = fakeDeps();
		const resolver = new GitBinaryResolver(deps);
		resolver.launch({ PATH: "/usr/bin" });
		await settle();
		state.existing.delete(CLT_GIT);
		expect(resolver.launch({ PATH: "/usr/bin" }).command).toBe("git");
	});

	test("follows a change of developer directory after the recheck interval", async () => {
		const { deps, state, calls } = fakeDeps();
		const resolver = new GitBinaryResolver(deps);
		const env = { PATH: "/usr/bin" };
		resolver.launch(env);
		await settle();

		state.time = 59_000;
		const before = calls.length;
		resolver.launch(env);
		await settle();
		expect(calls.length).toBe(before);

		state.time = 61_000;
		expect(resolver.launch(env).command).toBe(CLT_GIT);
		await settle();
		// Same directory: only xcode-select ran.
		expect(calls.slice(before)).toEqual(["/usr/bin/xcode-select -p"]);

		state.developerDir = XCODE;
		state.xcrunFind = XCODE_GIT;
		state.time = 130_000;
		resolver.launch(env);
		await settle();
		expect(resolver.launch(env).command).toBe(XCODE_GIT);
	});
});

describe.skipIf(process.platform !== "darwin")("on this Mac", () => {
	test("simple-git runs the direct git with the env the shim would have given it", async () => {
		const env = { ...process.env, PATH: "/usr/bin:/bin" };
		const direct = await findDirectGit(env);
		if (!direct) return; // no developer tools here
		for (let i = 0; i < 100 && gitLaunch(env).command === "git"; i++) {
			await new Promise((resolve) => setTimeout(resolve, 20));
		}
		expect(gitLaunch(env).command).toBe(direct.binary);

		const dir = mkdtempSync(join(tmpdir(), "git-binary-"));
		try {
			const probe = ["-c", "alias.e=!/usr/bin/env -0", "e"];
			const viaDirect = await createUserSimpleGit(dir, { env }).raw(probe);
			const viaShim = (
				await promisify(execFile)("/usr/bin/git", probe, { cwd: dir, env })
			).stdout;
			const entries = (out: string) => new Set(out.split("\0"));
			const fromSimpleGit = entries(viaDirect);
			// simple-git's own addition, there with or without the shim.
			fromSimpleGit.delete("GIT_TEST_DISALLOW_ABBREVIATED_OPTIONS=false");
			expect(fromSimpleGit).toEqual(entries(viaShim));
		} finally {
			rmSync(dir, { recursive: true, force: true });
		}
	});
});
