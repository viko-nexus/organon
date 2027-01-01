import { spawnSync } from "node:child_process";
import { homedir } from "node:os";
import { dirname, isAbsolute, join } from "node:path";

/** The first cargo that runs: `CARGO`, `PATH`, then the usual rustup places. */
export function findCargo(): string | null {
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

/** `PATH` with the cargo's own folder first: rustup's cargo runs rustc from there. */
export function cargoPath(command: string, path = process.env.PATH): string {
	return isAbsolute(command)
		? [dirname(command), path].filter(Boolean).join(":")
		: (path ?? "");
}

/** Runs the Rust `organon` CLI from source with the caller's arguments; exits with its code. */
export function runRustCli(
	args: string[],
	env: NodeJS.ProcessEnv = process.env,
): never {
	const cargo = findCargo();
	if (!cargo) {
		console.error(
			"cargo not found: install Rust or set CARGO (docs/tech/build.md)",
		);
		process.exit(1);
	}
	const result = spawnSync(
		cargo,
		[
			"run",
			"-q",
			"--manifest-path",
			join(import.meta.dirname, "../../app-rs/Cargo.toml"),
			"-p",
			"organon-cli",
			"--",
			...args,
		],
		{ stdio: "inherit", env: { ...env, PATH: cargoPath(cargo, env.PATH) } },
	);
	process.exit(result.status ?? 1);
}
