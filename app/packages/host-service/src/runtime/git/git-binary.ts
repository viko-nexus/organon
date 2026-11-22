import { execFile } from "node:child_process";
import { constants, existsSync } from "node:fs";
import { access, stat } from "node:fs/promises";
import { isAbsolute, join } from "node:path";

// On macOS /usr/bin/git is a shim: on every call it asks xcrun for the
// developer tools' git (about 17 ms per git process on the owner's Mac, paid
// by every status poll and diff), adds a few variables to the environment
// (SDKROOT, CPATH, LIBRARY_PATH, MANPATH) and runs that git. When PATH leads to
// the shim, do that work once per environment instead: spawn the same git with
// the same environment. Anything that would make the two differ (a
// working-directory-relative PATH entry, xcrun logging, a warning from the
// shim, a missing tool) keeps plain "git".

const APPLE_GIT_SHIM = "/usr/bin/git";
// What spawn searches when the env has no PATH (libuv's default).
const DEFAULT_PATH = "/usr/bin:/bin";
// Prints the environment git hands its child processes (hooks, filters,
// aliases), NUL-separated, so the shim's additions can be read off.
const ENV_PROBE_ARGS = [
	"-c",
	"alias.organon-env=!/usr/bin/env -0",
	"organon-env",
];
// How often a cached answer is checked against the active developer
// directory (`xcode-select -s` while the app runs).
const RECHECK_MS = 60_000;
// The variables xcrun reads (man xcrun, ENVIRONMENT), MANPATH, which it also
// rewrites, and PATH, which picks the shim. Unset and empty differ.
const KEY_VARIABLES = [
	"PATH",
	"DEVELOPER_DIR",
	"TOOLCHAINS",
	"SDKROOT",
	"CPATH",
	"LIBRARY_PATH",
	"MANPATH",
	"xcrun_log",
	"xcrun_nocache",
	"xcrun_verbose",
] as const;

export type Env = Record<string, string | undefined>;

export interface RunResult {
	stdout: string;
	stderr: string;
}

export interface GitBinaryDeps {
	platform: NodeJS.Platform;
	/** Runs in `/`; rejects when the command fails or is missing. */
	run: (command: string, args: string[], env: Env) => Promise<RunResult>;
	isExecutable: (path: string) => Promise<boolean>;
	exists: (path: string) => boolean;
	now: () => number;
}

/** The developer tools' git and what the shim adds to its environment. */
export interface DirectGit {
	binary: string;
	extraEnv: Record<string, string>;
	developerDir: string;
}

export interface GitLaunch {
	/** An absolute path to git, or "git" to let PATH (and the shim) decide. */
	command: string;
	/** The env to spawn with; `undefined` inherits the process env as before. */
	env: Env | undefined;
}

const defaultDeps: GitBinaryDeps = {
	platform: process.platform,
	run: (command, args, env) =>
		new Promise((resolve, reject) => {
			execFile(
				command,
				args,
				{ env, cwd: "/", timeout: 5_000, maxBuffer: 1024 * 1024 },
				(error, stdout, stderr) =>
					error ? reject(error) : resolve({ stdout, stderr }),
			);
		}),
	isExecutable: async (path) => {
		try {
			if (!(await stat(path)).isFile()) return false;
			await access(path, constants.X_OK);
			return true;
		} catch {
			return false;
		}
	},
	exists: existsSync,
	now: Date.now,
};

async function runOrNull(
	deps: GitBinaryDeps,
	command: string,
	args: string[],
	env: Env,
): Promise<RunResult | null> {
	try {
		return await deps.run(command, args, env);
	} catch {
		return null;
	}
}

async function developerDirectory(
	env: Env,
	deps: GitBinaryDeps,
): Promise<string | null> {
	const out = await runOrNull(deps, "/usr/bin/xcode-select", ["-p"], env);
	return out?.stdout.trim() || null;
}

/** Whether spawning plain "git" with `env` runs Apple's shim, whatever the cwd. */
async function pathLeadsToShim(
	env: Env,
	deps: GitBinaryDeps,
): Promise<boolean> {
	for (const dir of (env.PATH ?? DEFAULT_PATH).split(":")) {
		// spawn resolves empty and relative entries against the child's cwd.
		if (!dir || !isAbsolute(dir)) return false;
		const candidate = join(dir, "git");
		if (await deps.isExecutable(candidate)) return candidate === APPLE_GIT_SHIM;
	}
	return false;
}

function parseEnv(output: string): Map<string, string> {
	const entries = new Map<string, string>();
	for (const entry of output.split("\0")) {
		const eq = entry.indexOf("=");
		if (eq > 0) entries.set(entry.slice(0, eq), entry.slice(eq + 1));
	}
	return entries;
}

/**
 * The git the shim would run for `env`, with the variables it would add, or
 * `null` when plain "git" must stay.
 */
export async function findDirectGit(
	env: Env,
	deps: GitBinaryDeps = defaultDeps,
): Promise<DirectGit | null> {
	if (deps.platform !== "darwin") return null;
	// xcrun logging writes to git's stderr, which a direct git would not.
	if (env.xcrun_log !== undefined || env.xcrun_verbose !== undefined) {
		return null;
	}
	if (!(await pathLeadsToShim(env, deps))) return null;
	// Without the developer tools both the shim and xcrun open Apple's install
	// prompt, so check they are there first, as detect-git does.
	const developerDir = await developerDirectory(env, deps);
	if (
		!developerDir ||
		!(await deps.isExecutable(join(developerDir, "usr", "bin", "git")))
	) {
		return null;
	}
	const binary = (
		await runOrNull(deps, "/usr/bin/xcrun", ["--find", "git"], env)
	)?.stdout.trim();
	if (
		!binary ||
		binary === APPLE_GIT_SHIM ||
		!(await deps.isExecutable(binary))
	) {
		return null;
	}
	const viaShim = await runOrNull(deps, APPLE_GIT_SHIM, ENV_PROBE_ARGS, env);
	const direct = await runOrNull(deps, binary, ENV_PROBE_ARGS, env);
	if (!viaShim || !direct || viaShim.stderr !== direct.stderr) return null;
	const shimEnv = parseEnv(viaShim.stdout);
	const directEnv = parseEnv(direct.stdout);
	if (shimEnv.size === 0) return null;
	const extraEnv: Record<string, string> = {};
	for (const [key, value] of shimEnv) {
		if (directEnv.get(key) !== value) extraEnv[key] = value;
	}
	// A variable the shim removes cannot be copied by adding variables.
	for (const key of directEnv.keys()) {
		if (!shimEnv.has(key)) return null;
	}
	return { binary, extraEnv, developerDir };
}

function cacheKey(env: Env): string {
	return KEY_VARIABLES.map((name) =>
		env[name] === undefined ? "\u0001" : `=${env[name]}`,
	).join("\0");
}

interface CacheEntry {
	direct: DirectGit | null;
	checkedAt: number;
}

export class GitBinaryResolver {
	private readonly entries = new Map<string, CacheEntry>();
	private readonly pending = new Set<string>();

	constructor(
		private readonly deps: GitBinaryDeps = defaultDeps,
		private readonly processEnv: () => Env = () => process.env,
	) {}

	/**
	 * How to spawn git with `env` (the process env when omitted). Never waits:
	 * until the one-time lookup for this env finishes it answers plain "git",
	 * which runs the same git through the shim, slower.
	 */
	launch(env?: Env): GitLaunch {
		const plain = { command: "git", env };
		if (this.deps.platform !== "darwin") return plain;
		const source = env ?? this.processEnv();
		const key = cacheKey(source);
		const entry = this.entries.get(key);
		if (!entry || this.deps.now() - entry.checkedAt >= RECHECK_MS) {
			this.refresh(key, source, entry);
		}
		const direct = entry?.direct;
		// Tools removed while the app runs: let the shim report it.
		if (!direct || !this.deps.exists(direct.binary)) return plain;
		return {
			command: direct.binary,
			env: { ...source, ...direct.extraEnv },
		};
	}

	private refresh(key: string, env: Env, entry: CacheEntry | undefined) {
		if (this.pending.has(key)) return;
		this.pending.add(key);
		const snapshot = { ...env };
		void this.lookUp(snapshot, entry)
			.catch(() => null)
			.then((direct) => {
				this.entries.set(key, { direct, checkedAt: this.deps.now() });
				this.pending.delete(key);
			});
	}

	private async lookUp(
		env: Env,
		entry: CacheEntry | undefined,
	): Promise<DirectGit | null> {
		// A recheck costs one process when the developer directory is unchanged.
		if (entry?.direct) {
			const developerDir = await developerDirectory(env, this.deps);
			if (developerDir === entry.direct.developerDir) return entry.direct;
		}
		return findDirectGit(env, this.deps);
	}
}

const defaultResolver = new GitBinaryResolver();

/** How to spawn git with `env`; see {@link GitBinaryResolver.launch}. */
export function gitLaunch(env?: Env): GitLaunch {
	return defaultResolver.launch(env);
}
