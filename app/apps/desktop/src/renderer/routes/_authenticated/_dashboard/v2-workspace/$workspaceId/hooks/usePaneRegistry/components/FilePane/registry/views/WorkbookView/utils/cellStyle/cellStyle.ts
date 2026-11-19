import type { CSSProperties } from "react";
import type { CellKind } from "../displayText";
import {
	type ExcelColor,
	resolveColor,
	type ThemePalette,
} from "../resolveColor";

interface ExcelBorderSide {
	style?: string;
	color?: ExcelColor;
}

export interface ExcelStyle {
	font?: {
		name?: string;
		size?: number;
		bold?: boolean;
		italic?: boolean;
		underline?: boolean | string;
		strike?: boolean;
		color?: ExcelColor;
	};
	fill?: {
		type?: string;
		pattern?: string;
		fgColor?: ExcelColor;
		stops?: { color?: ExcelColor }[];
	};
	border?: {
		top?: ExcelBorderSide;
		left?: ExcelBorderSide;
		bottom?: ExcelBorderSide;
		right?: ExcelBorderSide;
	};
	alignment?: {
		horizontal?: string;
		vertical?: string;
		wrapText?: boolean;
		indent?: number;
	};
}

const BORDER_STYLES: Record<string, string> = {
	thin: "1px solid",
	hair: "1px solid",
	medium: "2px solid",
	thick: "3px solid",
	dashed: "1px dashed",
	dotted: "1px dotted",
	double: "3px double",
	mediumDashed: "2px dashed",
	dashDot: "1px dashed",
	mediumDashDot: "2px dashed",
	dashDotDot: "1px dotted",
	mediumDashDotDot: "2px dotted",
	slantDashDot: "2px dashed",
};

const DEFAULT_ALIGN: Record<CellKind, CSSProperties["textAlign"]> = {
	number: "right",
	date: "right",
	boolean: "center",
	error: "center",
	string: "left",
	empty: "left",
};

const TEXT_ALIGN: Record<string, CSSProperties["textAlign"]> = {
	left: "left",
	center: "center",
	centerContinuous: "center",
	right: "right",
	justify: "justify",
	distributed: "justify",
	fill: "left",
};

const VERTICAL_ALIGN: Record<string, CSSProperties["verticalAlign"]> = {
	top: "top",
	middle: "middle",
	bottom: "bottom",
	justify: "middle",
	distributed: "middle",
};

function borderSide(
	side: ExcelBorderSide | undefined,
	palette: ThemePalette,
): string | undefined {
	const line = side?.style ? BORDER_STYLES[side.style] : undefined;
	if (!line) return undefined;
	return `${line} ${resolveColor(side?.color, palette) ?? "#000000"}`;
}

/** Turns an Excel cell style into CSS for the sheet grid. */
export function cellStyle(
	style: ExcelStyle | undefined,
	palette: ThemePalette,
	kind: CellKind,
): CSSProperties {
	const css: CSSProperties = {};
	const font = style?.font;
	if (font) {
		if (font.bold) css.fontWeight = 700;
		if (font.italic) css.fontStyle = "italic";
		const lines = [
			font.underline ? "underline" : "",
			font.strike ? "line-through" : "",
		].filter(Boolean);
		if (lines.length > 0) css.textDecoration = lines.join(" ");
		if (font.size) css.fontSize = `${font.size}pt`;
		if (font.name)
			css.fontFamily = `"${font.name}", Calibri, Arial, sans-serif`;
		const color = resolveColor(font.color, palette);
		if (color) css.color = color;
	}

	const fill = style?.fill;
	if (fill?.type === "pattern" && fill.pattern && fill.pattern !== "none") {
		const color = resolveColor(fill.fgColor, palette);
		if (color) css.backgroundColor = color;
	} else if (fill?.type === "gradient") {
		const color = resolveColor(fill.stops?.[0]?.color, palette);
		if (color) css.backgroundColor = color;
	}

	const border = style?.border;
	const top = borderSide(border?.top, palette);
	const right = borderSide(border?.right, palette);
	const bottom = borderSide(border?.bottom, palette);
	const left = borderSide(border?.left, palette);
	if (top) css.borderTop = top;
	if (right) css.borderRight = right;
	if (bottom) css.borderBottom = bottom;
	if (left) css.borderLeft = left;

	const alignment = style?.alignment;
	css.textAlign =
		(alignment?.horizontal && TEXT_ALIGN[alignment.horizontal]) ||
		DEFAULT_ALIGN[kind];
	css.verticalAlign =
		(alignment?.vertical && VERTICAL_ALIGN[alignment.vertical]) || "bottom";
	if (alignment?.wrapText) css.whiteSpace = "pre-wrap";
	if (alignment?.indent) css.paddingLeft = alignment.indent * 10;
	return css;
}
