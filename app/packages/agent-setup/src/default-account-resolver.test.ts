import { describe, expect, it } from "bun:test";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildDefaultAccountResolver } from "./agent-wrappers-common";

/** Runs the resolver block under bash and returns the resulting env var. */
function resolve(env: Record<string, string | undefined>): string {
	const script = `${buildDefaultAccountResolver(
		"CLAUDE_CONFIG_DIR",
		"default-claude-config-dir",
	)}printf "%s" "\${CLAUDE_CONFIG_DIR:-<unset>}"`;
	const cleanEnv: Record<string, string> = { PATH: process.env.PATH ?? "" };
	for (const [key, value] of Object.entries(env)) {
		if (value !== undefined) cleanEnv[key] = value;
	}
	return execFileSync("bash", ["-c", script], {
		env: cleanEnv,
		encoding: "utf-8",
	});
}

function resolveWithTwin(env: Record<string, string | undefined>): string {
	const script = `${buildDefaultAccountResolver(
		"CLAUDE_CONFIG_DIR",
		"default-claude-config-dir",
	)}printf "%s|%s" "\${CLAUDE_CONFIG_DIR:-<unset>}" "\${ORGANON_DEFAULT_CLAUDE_CONFIG_DIR:-<unset>}"`;
	const cleanEnv: Record<string, string> = { PATH: process.env.PATH ?? "" };
	for (const [key, value] of Object.entries(env)) {
		if (value !== undefined) cleanEnv[key] = value;
	}
	return execFileSync("bash", ["-c", script], {
		env: cleanEnv,
		encoding: "utf-8",
	});
}

function resolveCodexWithTwin(env: Record<string, string | undefined>): string {
	const script = `${buildDefaultAccountResolver(
		"CODEX_HOME",
		"default-codex-home",
		"ORGANON_AMBIENT_CODEX_HOME",
	)}printf "%s|%s" "\${CODEX_HOME:-<unset>}" "\${ORGANON_DEFAULT_CODEX_HOME:-<unset>}"`;
	const cleanEnv: Record<string, string> = { PATH: process.env.PATH ?? "" };
	for (const [key, value] of Object.entries(env)) {
		if (value !== undefined) cleanEnv[key] = value;
	}
	return execFileSync("bash", ["-c", script], {
		env: cleanEnv,
		encoding: "utf-8",
	});
}

function makeHome(pointer: string | null): {
	home: string;
	profile: string;
} {
	const home = mkdtempSync(join(tmpdir(), "organon-resolver-"));
	const profile = join(home, "profile");
	mkdirSync(join(home, "state"), { recursive: true });
	mkdirSync(profile);
	if (pointer !== null) {
		writeFileSync(join(home, "state", "default-claude-config-dir"), pointer);
	}
	return { home, profile };
}

describe("buildDefaultAccountResolver", () => {
	it("adopts the pointer in a Organon terminal with no spawn-time value", () => {
		const { home, profile } = makeHome("");
		writeFileSync(join(home, "state", "default-claude-config-dir"), profile);
		expect(resolve({ ORGANON_TERMINAL_ID: "t1", ORGANON_HOME_DIR: home })).toBe(
			profile,
		);
	});

	it("re-resolves over a stale Organon-injected value", () => {
		const { home, profile } = makeHome(null);
		writeFileSync(join(home, "state", "default-claude-config-dir"), profile);
		expect(
			resolve({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: "/tmp/old-spawn-time-default",
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: "/tmp/old-spawn-time-default",
			}),
		).toBe(profile);
	});

	it("updates the injection marker when it adopts a new pointer", () => {
		const { home, profile } = makeHome(null);
		writeFileSync(join(home, "state", "default-claude-config-dir"), profile);
		expect(
			resolveWithTwin({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: "/tmp/old-spawn-time-default",
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: "/tmp/old-spawn-time-default",
			}),
		).toBe(`${profile}|${profile}`);
	});

	it("clears a stale injected value when the pointer says system default", () => {
		const { home, profile } = makeHome("");
		expect(
			resolve({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: profile,
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: profile,
			}),
		).toBe("<unset>");
	});

	it("clears the injection marker with the injected value", () => {
		const { home, profile } = makeHome("");
		expect(
			resolveWithTwin({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: profile,
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: profile,
			}),
		).toBe("<unset>|<unset>");
	});

	it("restores the ambient Codex home when switching to system default", () => {
		const { home, profile } = makeHome(null);
		const ambient = join(home, "custom-codex");
		writeFileSync(join(home, "state", "default-codex-home"), "");
		expect(
			resolveCodexWithTwin({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CODEX_HOME: profile,
				ORGANON_DEFAULT_CODEX_HOME: profile,
				ORGANON_AMBIENT_CODEX_HOME: ambient,
			}),
		).toBe(`${ambient}|${ambient}`);
	});

	it("adopts a later Codex profile over an injected ambient default", () => {
		const { home, profile } = makeHome(null);
		const ambient = join(home, "custom-codex");
		writeFileSync(join(home, "state", "default-codex-home"), profile);
		expect(
			resolveCodexWithTwin({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CODEX_HOME: ambient,
				ORGANON_DEFAULT_CODEX_HOME: ambient,
				ORGANON_AMBIENT_CODEX_HOME: ambient,
			}),
		).toBe(`${profile}|${profile}`);
	});

	it("never overrides a value the user exported by hand", () => {
		const { home, profile } = makeHome(null);
		writeFileSync(join(home, "state", "default-claude-config-dir"), profile);
		expect(
			resolve({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: "/tmp/user-picked-this",
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: profile,
			}),
		).toBe("/tmp/user-picked-this");
	});

	it("does nothing outside Organon terminals", () => {
		const { home, profile } = makeHome(null);
		writeFileSync(join(home, "state", "default-claude-config-dir"), profile);
		expect(resolve({ ORGANON_HOME_DIR: home })).toBe("<unset>");
	});

	it("does nothing when the pointer file is missing (older host build)", () => {
		const { home } = makeHome(null);
		expect(
			resolve({
				ORGANON_TERMINAL_ID: "t1",
				ORGANON_HOME_DIR: home,
				CLAUDE_CONFIG_DIR: "/tmp/spawn-time",
				ORGANON_DEFAULT_CLAUDE_CONFIG_DIR: "/tmp/spawn-time",
			}),
		).toBe("/tmp/spawn-time");
	});

	it("ignores a pointer at a vanished dir instead of booting signed out", () => {
		const { home } = makeHome("/tmp/deleted-profile-dir-that-is-gone");
		expect(resolve({ ORGANON_TERMINAL_ID: "t1", ORGANON_HOME_DIR: home })).toBe(
			"<unset>",
		);
	});
});
