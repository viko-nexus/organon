import { copyFile, mkdir, readdir, rm } from "node:fs/promises";
import { basename, join } from "node:path";

function stamp(date: Date): string {
	const iso = date.toISOString();
	return `${iso.slice(0, 10).replaceAll("-", "")}-${iso.slice(11, 19).replaceAll(":", "")}`;
}

/**
 * Copies a file into the backup folder before Organon overwrites it, and
 * keeps the newest `keep` copies. Names sort by time.
 */
export async function backupFile({
	path,
	backupDir,
	now = new Date(),
	keep = 50,
}: {
	path: string;
	backupDir: string;
	now?: Date;
	keep?: number;
}): Promise<string> {
	await mkdir(backupDir, { recursive: true });
	const target = join(backupDir, `${stamp(now)}-${basename(path)}`);
	await copyFile(path, target);
	const names = (await readdir(backupDir)).sort();
	await Promise.all(
		names
			.slice(0, Math.max(0, names.length - keep))
			.map((name) => rm(join(backupDir, name), { force: true })),
	);
	return target;
}
