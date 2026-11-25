import { expect, test } from "bun:test";
import type { ServerDisk } from "shared/servers";
import { formatSpace, watchedDisk } from "./diskSpace";

const disk = (mount: string, percent: number, availableKb = 1): ServerDisk => ({
	mount,
	type: "ext4",
	sizeKb: 100,
	usedKb: percent,
	availableKb,
	percent,
});

test("watches the fullest disk that holds data, not a small boot partition", () => {
	expect(
		watchedDisk([disk("/", 31), disk("/boot", 45), disk("/boot/efi", 60)])
			?.mount,
	).toBe("/");
	expect(watchedDisk([disk("/", 31), disk("/data", 88)])?.mount).toBe("/data");
});

test("falls back to boot partitions when they are all there is", () => {
	expect(watchedDisk([disk("/boot", 21)])?.mount).toBe("/boot");
	expect(watchedDisk([])).toBeNull();
});

test("space reads short enough for the middle of a ring", () => {
	const gb = 1024 * 1024;
	expect(formatSpace(67.4 * gb)).toBe("67 GB");
	expect(formatSpace(4.56 * gb)).toBe("4.6 GB");
	expect(formatSpace(820 * 1024)).toBe("820 MB");
	expect(formatSpace(1.5 * 1024 * gb)).toBe("1.5 TB");
});
