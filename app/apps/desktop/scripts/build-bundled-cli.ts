import { spawnSync } from "node:child_process";
import {
	copyFileSync,
	existsSync,
	mkdirSync,
	realpathSync,
	rmSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { cargoPath, findCargo } from "../../../scripts/cargo";

// The `organon` CLI in Rust (phase 30, D-135), built from app-rs like the host
// (build-next-host.ts). The desktop's `~/.organon/bin` shim runs it.
const desktopDir = resolve(import.meta.dirname, "..");
const workspaceDir = resolve(desktopDir, "../../../app-rs");
const crate = "organon-cli";
const binary = "organon";
const outfile = resolve(desktopDir, "dist/resources/bin", binary);
const TARGET_PLATFORM = process.env.TARGET_PLATFORM ?? process.platform;
const TARGET_ARCH = process.env.TARGET_ARCH ?? process.arch;
// Linux only for CI's smoke test (cli-bundle.yml); the app ships for macOS.
const RUST_TARGETS: Record<string, Record<string, string>> = {
	darwin: { arm64: "aarch64-apple-darwin", x64: "x86_64-apple-darwin" },
	linux: {
		arm64: "aarch64-unknown-linux-gnu",
		x64: "x86_64-unknown-linux-gnu",
	},
};

function main() {
	// A failed build must not ship the binary an earlier build left here.
	rmSync(outfile, { force: true });
	const target = RUST_TARGETS[TARGET_PLATFORM]?.[TARGET_ARCH];
	if (!target) {
		throw new Error(
			`[cli] unsupported target ${TARGET_PLATFORM}/${TARGET_ARCH}`,
		);
	}
	if (!existsSync(join(workspaceDir, "Cargo.toml"))) {
		throw new Error(`[cli] no Cargo workspace at ${workspaceDir}`);
	}
	const command = findCargo();
	if (!command) {
		throw new Error(
			"[cli] cargo not found: install Rust or set CARGO (docs/tech/build.md)",
		);
	}
	const home = homedir();
	const repo = realpathSync(resolve(workspaceDir, ".."));
	// No build-machine paths in the app: panic locations and C sources name the
	// home folder and the checkout unless they are remapped (docs/tech/build.md).
	// The checkout comes last so it wins when it sits inside the home folder.
	const env: Record<string, string | undefined> = {
		...process.env,
		// One flag per field, so a path with a space stays one argument.
		CARGO_ENCODED_RUSTFLAGS: [
			`--remap-path-prefix=${home}=/home`,
			`--remap-path-prefix=${repo}=/organon`,
		].join("\x1f"),
		CFLAGS: [
			process.env.CFLAGS,
			`-ffile-prefix-map=${home}=/home`,
			`-ffile-prefix-map=${repo}=/organon`,
		]
			.filter(Boolean)
			.join(" "),
		PATH: cargoPath(command),
	};
	const result = spawnSync(
		command,
		["build", "--release", "-j", "2", "--target", target, "-p", crate],
		{ cwd: workspaceDir, env, stdio: "inherit" },
	);
	if (result.status !== 0) {
		throw new Error(
			`[cli] ${result.error?.message ?? `cargo exited with ${result.status}`}`,
		);
	}
	const targetDir = process.env.CARGO_TARGET_DIR
		? resolve(workspaceDir, process.env.CARGO_TARGET_DIR)
		: join(workspaceDir, "target");
	mkdirSync(dirname(outfile), { recursive: true });
	copyFileSync(join(targetDir, target, "release", binary), outfile);
	// The profile's strip runs rust-objcopy, which can fail without a word
	// (build-next-host.ts); its debug map names build paths.
	const strip = spawnSync(
		TARGET_PLATFORM === "darwin" ? "/usr/bin/strip" : "strip",
		["-S", outfile],
		{ stdio: "inherit" },
	);
	if (strip.status !== 0) throw new Error("[cli] strip -S failed");
	console.log(`[cli] built ${outfile} for ${target}`);
}

main();
