import { spawnSync } from "node:child_process";
import {
	copyFileSync,
	existsSync,
	mkdirSync,
	realpathSync,
	rmSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, isAbsolute, join, resolve } from "node:path";

// The Rust host (D-60), built from app-rs and shipped beside the transcriber. The desktop
// has no other host since phase 13 R5, so a build without it fails.
const desktopDir = resolve(import.meta.dirname, "..");
const workspaceDir = resolve(desktopDir, "../../../app-rs");
const binary = "organon-next-host";
const outfile = resolve(desktopDir, "dist/resources/bin", binary);
const TARGET_PLATFORM = process.env.TARGET_PLATFORM ?? process.platform;
const TARGET_ARCH = process.env.TARGET_ARCH ?? process.arch;
const RUST_TARGETS: Record<string, string> = {
	arm64: "aarch64-apple-darwin",
	x64: "x86_64-apple-darwin",
};

function cargo(): string | null {
	const candidates = [
		process.env.CARGO,
		"cargo",
		"/opt/homebrew/opt/rustup/bin/cargo",
		join(homedir(), ".cargo/bin/cargo"),
	].filter((candidate): candidate is string => Boolean(candidate));
	for (const candidate of candidates) {
		const probe = spawnSync(candidate, ["--version"], { stdio: "ignore" });
		if (probe.status === 0) return candidate;
	}
	return null;
}

function main() {
	// A failed build must not ship the binary an earlier build left here.
	rmSync(outfile, { force: true });
	if (TARGET_PLATFORM !== "darwin") {
		throw new Error(`[next-host] macOS only, not ${TARGET_PLATFORM}`);
	}
	const target = RUST_TARGETS[TARGET_ARCH];
	if (!target) throw new Error(`[next-host] unsupported arch ${TARGET_ARCH}`);
	if (!existsSync(join(workspaceDir, "Cargo.toml"))) {
		throw new Error(`[next-host] no Cargo workspace at ${workspaceDir}`);
	}
	const command = cargo();
	if (!command) {
		throw new Error(
			"[next-host] cargo not found: install Rust or set CARGO (docs/tech/build.md)",
		);
	}
	const home = homedir();
	const repo = realpathSync(resolve(workspaceDir, ".."));
	// No build-machine paths in the app: panic locations and C sources name the
	// home folder and the checkout unless they are remapped (docs/tech/build.md).
	// The checkout comes last so it wins when it sits inside the home folder.
	const rustflags = [
		`--remap-path-prefix=${home}=/home`,
		`--remap-path-prefix=${repo}=/organon`,
	];
	const env: Record<string, string | undefined> = {
		...process.env,
		// One flag per field, so a home folder with a space stays one argument.
		// It wins over RUSTFLAGS, which cargo then ignores.
		CARGO_ENCODED_RUSTFLAGS: rustflags.join("\x1f"),
		CFLAGS: [
			process.env.CFLAGS,
			`-ffile-prefix-map=${home}=/home`,
			`-ffile-prefix-map=${repo}=/organon`,
		]
			.filter(Boolean)
			.join(" "),
	};
	// rustup's cargo runs rustc from its own folder, which may not be on PATH.
	if (isAbsolute(command)) {
		env.PATH = [dirname(command), process.env.PATH].filter(Boolean).join(":");
	}
	const result = spawnSync(
		command,
		// Two jobs: a release build of the whole tree with more swaps the Mac.
		["build", "--release", "-j", "2", "--target", target, "-p", binary],
		{ cwd: workspaceDir, env, stdio: "inherit" },
	);
	if (result.status !== 0) {
		throw new Error(
			`[next-host] ${result.error?.message ?? `cargo exited with ${result.status}`}`,
		);
	}
	const targetDir = process.env.CARGO_TARGET_DIR
		? resolve(workspaceDir, process.env.CARGO_TARGET_DIR)
		: join(workspaceDir, "target");
	mkdirSync(dirname(outfile), { recursive: true });
	copyFileSync(join(targetDir, target, "release", binary), outfile);
	// The profile's strip runs rust-objcopy, which fails without a word when
	// it cannot load libLLVM (2026-12-12); its debug map names build paths.
	const strip = spawnSync("/usr/bin/strip", ["-S", outfile], {
		stdio: "inherit",
	});
	if (strip.status !== 0) throw new Error("[next-host] strip -S failed");
	console.log(`[next-host] built ${outfile} for ${target}`);
}

main();
