/** Theme colors in scheme order: dk1, lt1, dk2, lt2, accent1-6, hlink, folHlink. */
export type ThemePalette = string[];

/** The Office theme Excel uses when a workbook has none. */
export const DEFAULT_THEME_PALETTE: ThemePalette = [
	"#000000",
	"#FFFFFF",
	"#44546A",
	"#E7E6E6",
	"#4472C4",
	"#ED7D31",
	"#A5A5A5",
	"#FFC000",
	"#5B9BD5",
	"#70AD47",
	"#0563C1",
	"#954F72",
];

const SCHEME_NAMES = [
	"dk1",
	"lt1",
	"dk2",
	"lt2",
	"accent1",
	"accent2",
	"accent3",
	"accent4",
	"accent5",
	"accent6",
	"hlink",
	"folHlink",
];

/** The legacy 64-color palette that `indexed` colors point into. */
const INDEXED_COLORS = (
	"000000 FFFFFF FF0000 00FF00 0000FF FFFF00 FF00FF 00FFFF " +
	"000000 FFFFFF FF0000 00FF00 0000FF FFFF00 FF00FF 00FFFF " +
	"800000 008000 000080 808000 800080 008080 C0C0C0 808080 " +
	"9999FF 993366 FFFFCC CCFFFF 660066 FF8080 0066CC CCCCFF " +
	"000080 FF00FF FFFF00 00FFFF 800080 800000 008080 0000FF " +
	"00CCFF CCFFFF CCFFCC FFFF99 99CCFF FF99CC CC99FF FFCC99 " +
	"3366FF 33CCCC 99CC00 FFCC00 FF9900 FF6600 666699 969696 " +
	"003366 339966 003300 333300 993300 993366 333399 333333"
).split(" ");

export interface ExcelColor {
	argb?: string;
	theme?: number;
	tint?: number;
	indexed?: number;
}

export function parseThemePalette(themeXml: string | undefined): ThemePalette {
	if (!themeXml) return DEFAULT_THEME_PALETTE;
	return SCHEME_NAMES.map((name, index) => {
		const block = themeXml.match(
			new RegExp(`<a:${name}>([\\s\\S]*?)</a:${name}>`),
		)?.[1];
		const hex =
			block?.match(/lastClr="([0-9A-Fa-f]{6})"/)?.[1] ??
			block?.match(/srgbClr val="([0-9A-Fa-f]{6})"/)?.[1];
		return hex
			? `#${hex.toUpperCase()}`
			: (DEFAULT_THEME_PALETTE[index] as string);
	});
}

function toHex(value: number): string {
	return Math.round(Math.min(255, Math.max(0, value)))
		.toString(16)
		.padStart(2, "0")
		.toUpperCase();
}

/** Applies an OOXML tint: lightness moves toward black (< 0) or white (> 0). */
function applyTint(hex: string, tint: number): string {
	const r = Number.parseInt(hex.slice(1, 3), 16) / 255;
	const g = Number.parseInt(hex.slice(3, 5), 16) / 255;
	const b = Number.parseInt(hex.slice(5, 7), 16) / 255;
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	let h = 0;
	let s = 0;
	let l = (max + min) / 2;
	if (max !== min) {
		const d = max - min;
		s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
		h =
			max === r
				? (g - b) / d + (g < b ? 6 : 0)
				: max === g
					? (b - r) / d + 2
					: (r - g) / d + 4;
		h /= 6;
	}
	l = tint < 0 ? l * (1 + tint) : l * (1 - tint) + tint;
	const hueToRgb = (p: number, q: number, t: number) => {
		const u = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
		if (u < 1 / 6) return p + (q - p) * 6 * u;
		if (u < 1 / 2) return q;
		if (u < 2 / 3) return p + (q - p) * (2 / 3 - u) * 6;
		return p;
	};
	if (s === 0) return `#${toHex(l * 255).repeat(3)}`;
	const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
	const p = 2 * l - q;
	return `#${toHex(hueToRgb(p, q, h + 1 / 3) * 255)}${toHex(hueToRgb(p, q, h) * 255)}${toHex(hueToRgb(p, q, h - 1 / 3) * 255)}`;
}

export function resolveColor(
	color: ExcelColor | undefined,
	palette: ThemePalette,
): string | undefined {
	if (!color) return undefined;
	let hex: string | undefined;
	if (color.argb && /^[0-9A-Fa-f]{8}$/.test(color.argb)) {
		hex = `#${color.argb.slice(2).toUpperCase()}`;
	} else if (typeof color.theme === "number") {
		// Excel numbers the first four theme colors light-first.
		const index = color.theme < 4 ? color.theme ^ 1 : color.theme;
		hex = palette[index];
	} else if (typeof color.indexed === "number") {
		const value = INDEXED_COLORS[color.indexed];
		hex = value ? `#${value}` : undefined;
	}
	if (!hex) return undefined;
	return color.tint ? applyTint(hex, color.tint) : hex;
}
