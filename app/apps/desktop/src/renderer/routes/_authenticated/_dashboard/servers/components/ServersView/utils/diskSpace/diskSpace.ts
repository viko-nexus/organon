import type { ServerDisk } from "shared/servers";

const isBootPartition = (mount: string) =>
	mount === "/boot" || mount.startsWith("/boot/");

/**
 * The disk whose space left the card shows: the fullest one that holds data.
 * A small /boot or /boot/efi partition is left out unless it is all there is.
 */
export function watchedDisk(disks: readonly ServerDisk[]): ServerDisk | null {
	const data = disks.filter((disk) => !isBootPartition(disk.mount));
	const candidates = data.length > 0 ? data : disks;
	if (candidates.length === 0) return null;
	return candidates.reduce((a, b) => (b.percent > a.percent ? b : a));
}

/** Space in the fewest characters: "67 GB", "4.6 GB", "820 MB", "1.5 TB". */
export function formatSpace(kb: number): string {
	const gb = kb / 1024 / 1024;
	if (gb >= 1024) return `${(gb / 1024).toFixed(1)} TB`;
	if (gb >= 10) return `${Math.round(gb)} GB`;
	if (gb >= 1) return `${gb.toFixed(1)} GB`;
	return `${Math.round(kb / 1024)} MB`;
}
