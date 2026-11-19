import { describe, expect, it } from "bun:test";
import { cellKind, displayParts, displayText } from "./displayText";

describe("displayText", () => {
	it("formats numbers with the cell's number format", () => {
		expect(displayText(42723, "#,##0")).toBe("42,723");
		expect(displayText(0.4, "0%")).toBe("40%");
		expect(displayText(1234.5, undefined)).toBe("1234.5");
	});

	it("keeps the currency in an accounting format", () => {
		const text = displayText(
			6600,
			'_("Rp"* #,##0_);_("Rp"* \\(#,##0\\);_("Rp"* "-"_);_(@_)',
		);
		expect(text).toContain("Rp");
		expect(text).toContain("6,600");
	});

	it("shows a formula's result, rich text, errors and booleans", () => {
		expect(displayText({ formula: "F7*D7", result: 281971800 }, "#,##0")).toBe(
			"281,971,800",
		);
		expect(
			displayText(
				{ richText: [{ text: "BoQ " }, { text: "Prama" }] },
				undefined,
			),
		).toBe("BoQ Prama");
		expect(displayText({ error: "#DIV/0!" }, undefined)).toBe("#DIV/0!");
		expect(displayText(true, undefined)).toBe("TRUE");
		expect(displayText(null, undefined)).toBe("");
	});

	it("formats dates as Excel does", () => {
		expect(displayText(new Date(Date.UTC(2026, 10, 19)), "dd/mm/yyyy")).toBe(
			"19/11/2026",
		);
	});
});

describe("displayParts", () => {
	it("splits an accounting format at its fill, as Excel pads it", () => {
		const accounting =
			'_("Rp"* #,##0_);_("Rp"* \\(#,##0\\);_("Rp"* "-"_);_(@_)';
		expect(displayParts(6600, accounting)).toEqual({
			text: "Rp 6,600",
			fill: ["Rp", "6,600"],
		});
		expect(displayParts(6600, "#,##0")).toEqual({ text: "6,600" });
	});
});

describe("cellKind", () => {
	it("classifies values, using a formula's result", () => {
		expect(cellKind(5)).toBe("number");
		expect(cellKind({ formula: "A1", result: "x" })).toBe("string");
		expect(cellKind({ error: "#N/A" })).toBe("error");
		expect(cellKind(new Date())).toBe("date");
		expect(cellKind(null)).toBe("empty");
	});
});
