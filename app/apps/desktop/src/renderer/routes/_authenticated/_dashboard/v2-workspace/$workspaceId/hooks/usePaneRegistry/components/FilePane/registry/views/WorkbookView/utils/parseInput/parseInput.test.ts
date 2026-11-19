import { describe, expect, it } from "bun:test";
import { parseInput } from "./parseInput";

describe("parseInput", () => {
	it("reads formulas, numbers, percents and booleans as Excel does", () => {
		expect(parseInput("=SUM(G7:G13)")).toEqual({
			kind: "formula",
			formula: "SUM(G7:G13)",
		});
		expect(parseInput("42723")).toEqual({ kind: "number", value: 42723 });
		expect(parseInput(" -12.5 ")).toEqual({ kind: "number", value: -12.5 });
		expect(parseInput("1,234.5")).toEqual({ kind: "number", value: 1234.5 });
		expect(parseInput("40%")).toEqual({ kind: "number", value: 0.4 });
		expect(parseInput("true")).toEqual({ kind: "boolean", value: true });
	});

	it("keeps everything else as text, and empty input clears the cell", () => {
		expect(parseInput("Rp 6.600")).toEqual({ kind: "text", value: "Rp 6.600" });
		expect(parseInput("=")).toEqual({ kind: "text", value: "=" });
		expect(parseInput("1,23")).toEqual({ kind: "text", value: "1,23" });
		expect(parseInput("")).toEqual({ kind: "empty" });
		expect(parseInput("'=abc")).toEqual({ kind: "text", value: "=abc" });
		expect(parseInput("'0012")).toEqual({ kind: "text", value: "0012" });
	});
});
