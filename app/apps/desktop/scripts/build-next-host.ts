import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";

// The Rust front door (D-60), built from app-rs and shipped beside the transcriber. Without
// it the desktop runs host-service alone, so a machine with no Rust toolchain still builds.
const desktopDir = resolve(import.meta.dirname, "..");
const workspaceDir = resolve(desktopDir, "../../../app-rs");
const binary = "organon-next-host";
const outfile = resolve(desktopDir, "dist/resources/bin", binary);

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
	if (process.platform !== "darwin") {
		console.log("[next-host] skipped: macOS only");
		return;
	}
	if (!existsSync(join(workspaceDir, "Cargo.toml"))) {
		console.warn(`[next-host] skipped: no Cargo workspace at ${workspaceDir}`);
		return;
	}
	const command = cargo();
	if (!command) {
		console.warn("[next-host] skipped: cargo not found");
		return;
	}
	const home = homedir();
	// No build-machine paths in the app: panic locations and C sources name the
	// home folder unless they are remapped (docs/tech/build.md).
	const env = {
		...process.env,
		RUSTFLAGS: [process.env.RUSTFLAGS, `--remap-path-prefix=${home}=/home`]
			.filter(Boolean)
			.join(" "),
		CFLAGS: [process.env.CFLAGS, `-ffile-prefix-map=${home}=/home`]
			.filter(Boolean)
			.join(" "),
	};
	const result = spawnSync(
		command,
		// Two jobs: a release build of the whole tree with more swaps the Mac.
		["build", "--release", "-j", "2", "-p", binary],
		{ cwd: workspaceDir, env, stdio: "inherit" },
	);
	if (result.status !== 0) {
		const reason =
			result.error?.message ?? `cargo exited with ${result.status}`;
		if (process.env.CI) throw new Error(`[next-host] ${reason}`);
		console.warn(`[next-host] skipped: ${reason}`);
		return;
	}
	mkdirSync(dirname(outfile), { recursive: true });
	copyFileSync(join(workspaceDir, "target/release", binary), outfile);
	console.log(`[next-host] built ${outfile}`);
}

main();
