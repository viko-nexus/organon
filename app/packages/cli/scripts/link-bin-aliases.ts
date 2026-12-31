import { rmSync, symlinkSync } from "node:fs";
import { join } from "node:path";
import { CLI_BIN_ALIASES } from "../src/lib/bin-aliases";

const BINARY = "organon";

/** Relative links, so the tarball, install.sh, Homebrew and `organon update` all carry them. */
export function linkBinAliases(
	binDir: string,
	aliases: readonly string[] = CLI_BIN_ALIASES,
): void {
	for (const alias of aliases) {
		// The binary itself: removing it and linking it to itself left no CLI.
		if (alias === BINARY) continue;
		const linkPath = join(binDir, alias);
		rmSync(linkPath, { force: true });
		symlinkSync(BINARY, linkPath);
	}
}
