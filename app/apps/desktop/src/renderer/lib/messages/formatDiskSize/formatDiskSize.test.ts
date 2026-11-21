import { describe, expect, test } from "bun:test";
import { formatDiskSize } from "./formatDiskSize";

describe("formatDiskSize", () => {
	test("shows megabytes, and gigabytes from 1,000 MB, as Finder does", () => {
		expect(formatDiskSize(485_400_000, "en")).toBe("485 MB");
		expect(formatDiskSize(1_250_000_000, "en")).toBe("1.3 GB");
		expect(formatDiskSize(0, "en")).toBe("0 MB");
	});
});
