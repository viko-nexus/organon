/**
 * Builds a standalone Organon CLI distribution tarball.
 *
 * Bundle layout (extracts into ~/organon/):
 *   bin/organon                 — Bun-compiled CLI binary
 *   bin/organon                  — Symlink to bin/organon (alias)
 *   bin/organon-host            — The Rust host (app-rs organon-next-host) for the target (D-130)
 *   lib/node                     — Standalone Node.js runtime, for the pty daemon and the ACP
 *                                  translators the host runs
 *   lib/pty-daemon.js            — Bundled pty daemon
 *   lib/chat-migrations/         — chat.db Drizzle migrations
 *   lib/node_modules/            — node-pty and the Claude ACP translator, with their deps
 *   share/migrations/            — host.db Drizzle migrations
 *
 * The Rust host builds for macOS only (apps/desktop/scripts/build-next-host.ts): a target it
 * cannot build stops the dist build.
 *
 * Usage:
 *   bun run scripts/build-dist.ts --target=darwin-arm64
 *   bun run scripts/build-dist.ts --target=darwin-x64
 */
import { spawn } from "node:child_process";
import {
	chmodSync,
	cpSync,
	existsSync,
	mkdirSync,
	readdirSync,
	readFileSync,
	realpathSync,
	renameSync,
	rmSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { linkBinAliases } from "./link-bin-aliases";

type Target = "darwin-arm64" | "darwin-x64" | "linux-x64" | "linux-arm64";

const VALID_TARGETS: Target[] = [
	"darwin-arm64",
	"darwin-x64",
	"linux-x64",
	"linux-arm64",
];
const NODE_VERSION = "22.23.4";

/**
 * Runtime packages the host's Node children load from lib/node_modules: the
 * pty daemon's native addon and the Claude ACP translator.
 */
const RUNTIME_PACKAGES = [
	"node-pty",
	"@agentclientprotocol/claude-agent-acp",
] as const;

function parseArgs(): { target: Target } {
	const targetArg = process.argv.find((a) => a.startsWith("--target="));
	if (!targetArg) {
		console.error("Missing required --target=<platform-arch>");
		console.error(`Valid targets: ${VALID_TARGETS.join(", ")}`);
		process.exit(1);
	}
	const target = targetArg.slice("--target=".length) as Target;
	if (!VALID_TARGETS.includes(target)) {
		console.error(`Invalid target: ${target}`);
		console.error(`Valid targets: ${VALID_TARGETS.join(", ")}`);
		process.exit(1);
	}
	return { target };
}

function targetParts(target: Target): { platform: string; arch: string } {
	const [platform, arch] = target.split("-") as [string, string];
	return { platform, arch };
}

function nodeArchiveName(target: Target): string {
	const { platform, arch } = targetParts(target);
	return `node-v${NODE_VERSION}-${platform}-${arch}`;
}

function nodeDownloadUrl(target: Target): string {
	return `https://nodejs.org/dist/v${NODE_VERSION}/${nodeArchiveName(target)}.tar.gz`;
}

async function exec(
	cmd: string,
	args: string[],
	cwd?: string,
	env?: NodeJS.ProcessEnv,
): Promise<void> {
	return new Promise((res, rej) => {
		const child = spawn(cmd, args, {
			cwd,
			env,
			stdio: "inherit",
		});
		child.on("exit", (code) => {
			if (code === 0) res();
			else rej(new Error(`${cmd} ${args.join(" ")} exited with ${code}`));
		});
		child.on("error", rej);
	});
}

/**
 * curl wrapper that retries on network/HTTP flake (GitHub Releases 5xx,
 * connection resets, etc). Writes atomically: download to a .partial
 * sibling first, then rename — so a previous half-written file can't be
 * mistaken for a cache hit on the next run. `--retry-all-errors` covers
 * 5xx as well as transport errors; without it curl only retries a small
 * subset by default.
 */
async function curlDownload(url: string, destPath: string): Promise<void> {
	const partial = `${destPath}.partial`;
	rmSync(partial, { force: true });
	await exec("curl", [
		"-fsSL",
		"--retry",
		"6",
		"--retry-delay",
		"2",
		"--retry-all-errors",
		"--connect-timeout",
		"15",
		"--max-time",
		"180",
		"-o",
		partial,
		url,
	]);
	renameSync(partial, destPath);
}

async function downloadAndExtractNode(
	target: Target,
	destDir: string,
): Promise<string> {
	const cacheDir = join(homedir(), ".organon-build-cache");
	if (!existsSync(cacheDir)) mkdirSync(cacheDir, { recursive: true });

	const archiveName = nodeArchiveName(target);
	const archivePath = join(cacheDir, `${archiveName}.tar.gz`);
	const extractedPath = join(cacheDir, archiveName);

	if (!existsSync(archivePath)) {
		console.log(`[build-dist] downloading ${nodeDownloadUrl(target)}`);
		await curlDownload(nodeDownloadUrl(target), archivePath);
	}

	if (!existsSync(extractedPath)) {
		console.log(`[build-dist] extracting Node.js for ${target}`);
		await exec("tar", ["-xzf", archivePath, "-C", cacheDir]);
	}

	const sourceBinary = join(extractedPath, "bin", "node");
	const destBinary = join(destDir, "node");
	cpSync(sourceBinary, destBinary);
	chmodSync(destBinary, 0o755);
	return destBinary;
}

function findPackagePath(
	packageName: string,
	startDir: string,
	repoRoot: string,
): string | null {
	let current = startDir;
	while (current.startsWith(repoRoot)) {
		const candidate = join(current, "node_modules", packageName);
		if (existsSync(candidate)) return realpathSync(candidate);
		const parent = dirname(current);
		if (parent === current) break;
		current = parent;
	}
	const fallbacks = [
		join(repoRoot, "packages", "host-service", "node_modules", packageName),
		join(repoRoot, "packages", "pty-daemon", "node_modules", packageName),
		join(repoRoot, "packages", "workspace-fs", "node_modules", packageName),
		join(repoRoot, "node_modules", packageName),
	];
	for (const fallback of fallbacks) {
		if (existsSync(fallback)) return realpathSync(fallback);
	}
	// Bun isolated store fallback: node_modules/.bun/<encoded>@<ver>/node_modules/<name>
	// where scoped names have `/` encoded as `+` in the store directory.
	// If multiple versions exist, error rather than silently picking one —
	// the walker is meant to be deterministic for reproducible tarballs.
	const bunStore = join(repoRoot, "node_modules", ".bun");
	if (existsSync(bunStore)) {
		const encoded = packageName.replace("/", "+");
		const prefix = `${encoded}@`;
		const matches = readdirSync(bunStore)
			.filter((entry) => entry.startsWith(prefix))
			.map((entry) => join(bunStore, entry, "node_modules", packageName))
			.filter((candidate) => existsSync(candidate));
		if (matches.length === 1) return realpathSync(matches[0] as string);
		if (matches.length > 1) {
			throw new Error(
				`Ambiguous Bun store matches for ${packageName}: ${matches.join(", ")}`,
			);
		}
	}
	return null;
}

function copyPackageWithDeps(
	packageName: string,
	startDir: string,
	repoRoot: string,
	destModules: string,
	copied: Set<string>,
	optional = false,
): void {
	if (copied.has(packageName)) return;

	const sourcePath = findPackagePath(packageName, startDir, repoRoot);
	if (!sourcePath) {
		if (optional) {
			console.warn(
				`[build-dist]   skipping peer dep not installed: ${packageName}`,
			);
			return;
		}
		throw new Error(
			`Package not found: ${packageName}. Run 'bun install' first.`,
		);
	}
	copied.add(packageName);

	const destPath = join(destModules, packageName);
	mkdirSync(dirname(destPath), { recursive: true });
	cpSync(sourcePath, destPath, { recursive: true, dereference: true });

	const packageJsonPath = join(sourcePath, "package.json");
	if (existsSync(packageJsonPath)) {
		const pkg = JSON.parse(readFileSync(packageJsonPath, "utf-8"));
		for (const dep of Object.keys(pkg.dependencies ?? {})) {
			copyPackageWithDeps(dep, sourcePath, repoRoot, destModules, copied);
		}
		// Packages we ship unbundled load their peer
		// deps from disk at module init — a bundled consumer's inlined copy
		// is invisible to them. Walk non-optional peers best-effort: one the
		// installer didn't materialize is skipped rather than failing the build.
		const peerMeta = pkg.peerDependenciesMeta ?? {};
		for (const dep of Object.keys(pkg.peerDependencies ?? {})) {
			if (peerMeta[dep]?.optional) continue;
			copyPackageWithDeps(dep, sourcePath, repoRoot, destModules, copied, true);
		}
	}
}

function copyRuntimePackages(libDir: string): void {
	const repoRoot = resolve(import.meta.dir, "../../..");
	const destModules = join(libDir, "node_modules");
	mkdirSync(destModules, { recursive: true });
	const copied = new Set<string>();

	const hostServiceDir = join(repoRoot, "packages", "host-service");
	for (const pkg of RUNTIME_PACKAGES) {
		console.log(`[build-dist]   copying ${pkg} (+ deps)`);
		copyPackageWithDeps(pkg, hostServiceDir, repoRoot, destModules, copied);
	}
}

/**
 * node-pty needs a build for the bundled Node runtime's ABI, not Electron's.
 * On macOS, desktop's `install:deps` runs electron-rebuild during root
 * `bun install` and clobbers the hoisted `build/Release/*.node` files with
 * Electron-ABI builds, so we delete `build/` and the `bindings` loader falls
 * through to its bundled `prebuilds/<target>/pty.node`.
 */
function fixNativeBinariesForNode(libDir: string, target: Target): void {
	const destModules = join(libDir, "node_modules");
	const { platform, arch } = targetParts(target);
	const nodePtyBuild = join(destModules, "node-pty", "build");
	if (platform === "darwin" && existsSync(nodePtyBuild)) {
		console.log(
			"[build-dist] removing node-pty build/ so bindings falls back to prebuilds/",
		);
		rmSync(nodePtyBuild, { recursive: true, force: true });
	}

	// node-pty's `prebuilds/darwin-{arch}/spawn-helper` ships from npm with
	// mode 0644. node-pty posix_spawnp's it as the actual fork helper at
	// terminal-open time — without +x the kernel returns EACCES and the
	// failure surfaces only as the cryptic "posix_spawnp failed" with no
	// errno. The normal install path runs `npm rebuild` which fixes the
	// mode; we ship raw prebuilds so we have to fix it ourselves.
	if (platform === "darwin") {
		const spawnHelper = join(
			destModules,
			"node-pty",
			"prebuilds",
			`darwin-${arch}`,
			"spawn-helper",
		);
		if (existsSync(spawnHelper)) {
			console.log(`[build-dist] chmod +x ${spawnHelper}`);
			chmodSync(spawnHelper, 0o755);
		}
	}
}

async function buildCli(target: Target, outputPath: string): Promise<void> {
	const cliDir = resolve(import.meta.dir, "..");
	await exec(
		"bunx",
		[
			"cli-framework",
			"build",
			`--target=bun-${target}`,
			`--outfile=${outputPath}`,
		],
		cliDir,
	);
}

/**
 * The Rust host for `target`, built by the desktop's script (one place for its
 * cargo flags), at `outfile`. A target it cannot build stops the dist (D-130).
 */
async function buildRustHost(target: Target, outfile: string): Promise<void> {
	const { platform, arch } = targetParts(target);
	const script = resolve(
		import.meta.dir,
		"../../../apps/desktop/scripts/build-next-host.ts",
	);
	try {
		await exec("bun", ["run", script], undefined, {
			...process.env,
			TARGET_PLATFORM: platform,
			TARGET_ARCH: arch,
			NEXT_HOST_OUTFILE: outfile,
		});
	} catch (error) {
		throw new Error(
			`[build-dist] no Rust host for ${target}, so no dist: \`organon start\` needs it (D-130). ${error instanceof Error ? error.message : String(error)}`,
		);
	}
}

async function buildPtyDaemon(): Promise<string> {
	const ptyDaemonDir = resolve(import.meta.dir, "../../pty-daemon");
	await exec("bun", ["run", "build:daemon"], ptyDaemonDir);
	return join(ptyDaemonDir, "dist", "pty-daemon.js");
}

async function main(): Promise<void> {
	const { target } = parseArgs();
	const cliDir = resolve(import.meta.dir, "..");
	const stagingRoot = join(cliDir, "dist", `organon-${target}`);

	if (existsSync(stagingRoot)) rmSync(stagingRoot, { recursive: true });
	mkdirSync(join(stagingRoot, "bin"), { recursive: true });
	mkdirSync(join(stagingRoot, "lib"), { recursive: true });
	mkdirSync(join(stagingRoot, "share"), { recursive: true });

	console.log(`[build-dist] target: ${target}`);
	console.log(`[build-dist] staging: ${stagingRoot}`);

	// First: it is the step a target can fail, and the slowest.
	console.log("[build-dist] building the Rust host");
	await buildRustHost(target, join(stagingRoot, "bin", "organon-host"));

	console.log("[build-dist] building CLI binary");
	await buildCli(target, join(stagingRoot, "bin", "organon"));
	linkBinAliases(join(stagingRoot, "bin"));

	// The host runs the pty daemon on lib/node, which finds node-pty in
	// lib/node_modules next to the script.
	console.log("[build-dist] building pty-daemon bundle");
	const ptyDaemonBundle = await buildPtyDaemon();
	cpSync(ptyDaemonBundle, join(stagingRoot, "lib", "pty-daemon.js"));

	console.log("[build-dist] fetching Node.js");
	await downloadAndExtractNode(target, join(stagingRoot, "lib"));

	console.log("[build-dist] copying runtime packages");
	copyRuntimePackages(join(stagingRoot, "lib"));

	console.log("[build-dist] fixing native binaries for Node runtime");
	fixNativeBinariesForNode(join(stagingRoot, "lib"), target);

	console.log("[build-dist] copying migrations");
	const hostCrate = resolve(import.meta.dir, "../../../../app-rs/crates/host");
	cpSync(
		join(hostCrate, "host-migrations"),
		join(stagingRoot, "share", "migrations"),
		{ recursive: true },
	);
	cpSync(
		join(hostCrate, "chat-migrations"),
		join(stagingRoot, "lib", "chat-migrations"),
		{ recursive: true },
	);

	const tarball = join(cliDir, "dist", `organon-${target}.tar.gz`);
	console.log(`[build-dist] creating ${tarball}`);
	// Tar from inside the staging dir so contents extract directly to the
	// install target (no top-level organon-<target>/ wrapper).
	await exec("tar", ["-czf", tarball, "-C", stagingRoot, "."]);

	console.log(`[build-dist] done: ${tarball}`);
}

await main();
