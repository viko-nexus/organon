const MEGABYTE = 1000 * 1000;

/** Disk sizes are decimal, as Finder shows them. */
export function shouldCleanCache(
	cacheBytes: number,
	limitMb: number | null,
): boolean {
	return limitMb !== null && cacheBytes > limitMb * MEGABYTE;
}
