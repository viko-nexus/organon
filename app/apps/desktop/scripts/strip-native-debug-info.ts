import { execFileSync } from "node:child_process";
import { closeSync, openSync, readdirSync, readSync } from "node:fs";
import { join } from "node:path";
import type { AfterPackContext } from "electron-builder";

const MACH_O_MAGICS = new Set([
	0xfeedface, 0xfeedfacf, 0xcefaedfe, 0xcffaedfe, 0xcafebabe, 0xbebafeca,
]);

function isMachO(file: string): boolean {
	const header = Buffer.alloc(4);
	const fd = openSync(file, "r");
	try {
		if (readSync(fd, header, 0, 4, 0) < 4) return false;
	} finally {
		closeSync(fd);
	}
	return MACH_O_MAGICS.has(header.readUInt32BE(0));
}

/** Every Mach-O file under `dir`: native modules and their helper programs. */
export function nativeBinaries(dir: string): string[] {
	const found: string[] = [];
	for (const entry of readdirSync(dir, { withFileTypes: true })) {
		const path = join(dir, entry.name);
		if (entry.isDirectory()) found.push(...nativeBinaries(path));
		else if (entry.isFile() && isMachO(path)) found.push(path);
	}
	return found.sort();
}

/**
 * Removes debug symbols. Their debug map names the source and object files
 * by absolute path, which puts the build machine's home folder in the app.
 */
export function stripDebugInfo(files: string[]): void {
	for (const file of files) {
		execFileSync("/usr/bin/strip", ["-S", file], { stdio: "ignore" });
	}
}

/** electron-builder `afterPack` step; it runs before signing. */
export async function stripNativeDebugInfo(
	context: AfterPackContext,
): Promise<void> {
	if (context.electronPlatformName !== "darwin") return;
	const appName = context.packager.appInfo.productFilename;
	const unpacked = join(
		context.appOutDir,
		`${appName}.app`,
		"Contents",
		"Resources",
		"app.asar.unpacked",
	);
	const files = nativeBinaries(unpacked);
	stripDebugInfo(files);
	console.log(`  • stripped debug info from ${files.length} native binaries`);
}
