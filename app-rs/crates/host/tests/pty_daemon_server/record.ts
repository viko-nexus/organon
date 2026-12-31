// Records what the Node pty daemon's TerminalColors and TerminalModes do with chosen and seeded
// random byte streams. The Rust tests in src/pty_daemon/server/{colors,modes}.rs must match
// vectors.json (phase 28 step 28-3).
//
//   cd app/packages/pty-daemon && bun ../../../app-rs/crates/host/tests/pty_daemon_server/record.ts

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { TerminalColors } from "../../../../../app/packages/pty-daemon/src/SessionStore/TerminalColors/index.ts";
import { TerminalModes } from "../../../../../app/packages/pty-daemon/src/TerminalModes/index.ts";

// Bytes as latin1 text: one char per byte, so ASCII stays readable and short.
const hex = (bytes: Uint8Array) => Buffer.from(bytes).toString("latin1");
const latin1 = (text: string) => Buffer.from(text, "latin1");

let seed = 0x28_03;
function random(): number {
	seed = (seed + 0x6d2b79f5) | 0;
	let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const pick = <T>(items: readonly T[]): T =>
	items[Math.floor(random() * items.length)] as T;

function randomStream(tokens: readonly string[], count: number): Buffer {
	return Buffer.concat(
		Array.from({ length: count }, () => latin1(pick(tokens))),
	);
}

function splitRandomly(bytes: Buffer): Buffer[] {
	const chunks: Buffer[] = [];
	let at = 0;
	while (at < bytes.length) {
		const size = 1 + Math.floor(random() * Math.min(24, bytes.length - at));
		chunks.push(bytes.subarray(at, at + size));
		at += size;
	}
	return chunks;
}

// ---------- colours ----------

const PALETTE = {
	foreground: "#eeeeee",
	background: "#151110",
	cursor: "#ffffff",
};
const LIGHT = {
	foreground: "#000000",
	background: "#ffffff",
	cursor: "#000000",
};
const COLOR_TOKENS = [
	"\x1b",
	"]",
	"[",
	"4",
	"10",
	"11",
	"12",
	"104",
	"110",
	"111",
	"112",
	"011",
	"52",
	";",
	"?",
	"\x07",
	"\x1b\\",
	"\xc2\x9d",
	"\xc2\x9c",
	"\xc2",
	"\x9c",
	"\x9d",
	"\x9b",
	"rgb:12/34/56",
	"rgb:1/2/3",
	"rgb:fff/0/8",
	"#abc",
	"#123456",
	"#123456789",
	"#0123456789ab",
	"c",
	"a",
	"text ",
	"\x18",
	"\x1a",
	"\x00",
	"\x7f",
	"0",
	"1",
	"255",
	"256",
	"x",
	"\xe2\x82\xac",
	"\xbf",
];

type ColorStep = { feed: string } | { configure: unknown; reset: boolean };

interface ColorCase {
	colors: unknown;
	light: boolean;
	steps: ColorStep[];
	outputs: string[];
	replies: string[][];
	flush: string;
}

function colorCase(
	colors: unknown,
	light: boolean,
	steps: ColorStep[],
): ColorCase {
	const terminal = new TerminalColors(colors as never, light);
	const outputs: string[] = [];
	const replies: string[][] = [];
	for (const step of steps) {
		if ("feed" in step) {
			const got: string[] = [];
			outputs.push(
				hex(terminal.feed(latin1(step.feed), (r) => got.push(hex(r)))),
			);
			replies.push(got);
		} else {
			terminal.configure(step.configure as never, step.reset);
			outputs.push("");
			replies.push([]);
		}
	}
	return {
		colors,
		light,
		steps,
		outputs,
		replies,
		flush: hex(terminal.flush()),
	};
}

const feeds = (...chunks: (string | Buffer)[]): ColorStep[] =>
	chunks.map((c) => ({ feed: typeof c === "string" ? c : hex(c) }));
const osc = (body: string, end = "\x07") => `\x1b]${body}${end}`;

const colorCases: ColorCase[] = [
	colorCase(
		PALETTE,
		false,
		feeds("before\x1b]11;?\x07after", "live\x1b]11;?\x1b\\tail"),
	),
	colorCase(
		undefined,
		false,
		feeds(osc("10;?;?;?"), osc("4;1;#123456;1;?;2;#abcdef")),
	),
	colorCase(
		undefined,
		true,
		feeds(osc("4;0001;?;2"), osc("4;22;?"), osc("011;?")),
	),
	colorCase(
		undefined,
		false,
		feeds(osc("10;#123456;?;#abcdef"), osc("10;?;?"), osc("12;?")),
	),
	colorCase(PALETTE, false, [
		...feeds(osc("11;#123456")),
		{ configure: PALETTE, reset: false },
		...feeds(osc("11;?")),
		{ configure: PALETTE, reset: true },
		...feeds(osc("11;?")),
		{ configure: LIGHT, reset: false },
		...feeds(
			osc("11;#654321"),
			"\x1bc",
			osc("11;?"),
			osc("4;1;#010203"),
			osc("104;1"),
			osc("4;1;?"),
		),
		{ configure: { foreground: "bad" }, reset: true },
		...feeds(osc("110"), osc("10;?"), osc("104"), osc("4;1;?")),
	]),
	colorCase(
		undefined,
		false,
		feeds("\xa3\xc2\x9d11;?\xc2\x9c\xa9", Buffer.from("1b5d31313bbf07", "hex")),
	),
	colorCase(
		undefined,
		false,
		feeds("\x1b]11;?\x1b[31mred", "\x1b]11;", "?\x1b", "\\", "\x1b]11;?\x1b"),
	),
	colorCase(
		undefined,
		false,
		feeds(osc(`52;c;${"x".repeat(17000)}`), osc("11;?")),
	),
	colorCase(
		undefined,
		false,
		feeds(`\x1b]11;${"x".repeat(17000)}`, "\x07after", osc("11;?")),
	),
	colorCase(undefined, false, feeds(`\x1b]0${"x".repeat(17000)}\x1b]11;?\x07`)),
	colorCase(
		undefined,
		false,
		feeds(`\xc2\x9d4;${"1".repeat(17000)}\xc2\x9c`, "\xc2\x9d11;?\x07"),
	),
	colorCase(undefined, false, feeds(`\x1b${"\x7f".repeat(17000)}`, "x")),
];
for (let n = 0; n < 250; n++) {
	const stream = randomStream(COLOR_TOKENS, 4 + Math.floor(random() * 40));
	const light = random() < 0.3;
	colorCases.push(
		colorCase(
			random() < 0.5 ? PALETTE : undefined,
			light,
			feeds(...splitRandomly(stream)),
		),
	);
}

// ---------- modes ----------

const MODE_TOKENS = [
	"\x1b",
	"[",
	"?",
	"1",
	"6",
	"7",
	"25",
	"45",
	"47",
	"66",
	"1000",
	"1002",
	"1003",
	"1004",
	"1006",
	"1016",
	"1047",
	"1049",
	"2004",
	"2026",
	"2031",
	"4",
	"9",
	"h",
	"l",
	"u",
	">",
	"<",
	"=",
	";",
	"2",
	"3",
	"!p",
	"c",
	"]",
	"777;organon-shell-ready",
	"\x07",
	"\x9c",
	"\xc2\x9b",
	"\x9b",
	"\xc2\x9d",
	"\xc2\x90",
	"\x18",
	"\x1a",
	"P",
	"X",
	"^",
	"_",
	"\\",
	"a",
	"\xe2\x82\xac",
	"\xf0\x9f\x98\x80",
	"\xc2",
	"\x9d",
	"99999999999",
	" ",
	"!",
	"\x7f",
	"\x00",
	"\r\n",
];

interface ModeCase {
	chunks: string[];
	disarms: string[];
	snapshot: unknown;
}

function modeCase(chunks: Buffer[]): ModeCase {
	const modes = new TerminalModes();
	const disarms = chunks.map((chunk) => {
		modes.feed(chunk);
		const disarm = modes.collectDisarm();
		return disarm ? hex(disarm) : "";
	});
	return { chunks: chunks.map(hex), disarms, snapshot: modes.snapshot() };
}

const enc = (...parts: string[]) => parts.map((p) => Buffer.from(p, "utf8"));
const marker = "\x1b]777;organon-shell-ready\x07";
const modeCases: ModeCase[] = [
	modeCase(
		enc("\x1b[?1;66;2004;1004h", "\x1b[?6;45h", "\x1b[?7l\x1b[?25l", "\x1b[4h"),
	),
	modeCase(
		enc("\x1b[?1002;1006h", "\x1b[?1003l", "\x1b[?1000h", "\x1b=", "\x1b>"),
	),
	modeCase(
		enc(
			"\x1b[>3u\x1b[>7u\x1b[?1049h\x1b[>5u\x1b[>15u",
			"\x1b[?1049l\x1b[<u",
			"\x1b[<u",
		),
	),
	modeCase(
		enc(
			"\x1b[=8;2u",
			"\x1b[=2;3u",
			"\x1b[=5u",
			"\x1b[=1;9u",
			"\x1b[!p",
			"\x1bc",
		),
	),
	modeCase(
		enc("\x1b[?2004\x18h", "\x1b[?200\x7f4h", "\x1b[?200é4h", "\x1b[?200😀4l"),
	),
	modeCase(
		enc(
			"\x1b]0;title ?2004h\x07",
			"\x1bPq",
			"[?2004h\x1b\\",
			"\x1b^",
			"\x1b_",
			"2004h",
		),
	),
	modeCase(enc("\x1b[?200", "4h", "\u009b?2004h", "\x1b]0;", "4l")),
	modeCase(
		enc(
			"\x1b[?2004;1004h\x1b[?1002h\x1b[?1006h\x1b[>7u",
			marker,
			`${marker}\x1b[?1004h\x1b[>7u`,
			marker,
		),
	),
	modeCase(
		enc(
			marker,
			"\x1b[?1004h\x1b[>7u\x1b[?1000h",
			marker,
			"\x1b[?1004h",
			marker,
		),
	),
	modeCase(
		enc(
			`\x1b[?${"1;".repeat(200)}2004h`,
			`\x1b]${"x".repeat(600)}\x07`,
			"\x1b[?2004h",
		),
	),
	modeCase(
		enc(
			`\x1b[?${"9".repeat(40)}h`,
			"\x1b[>99999999999u",
			"\x1b[=99999999999;3u",
		),
	),
];
for (let n = 0; n < 250; n++) {
	modeCases.push(
		modeCase(
			splitRandomly(randomStream(MODE_TOKENS, 4 + Math.floor(random() * 40))),
		),
	);
}

writeFileSync(
	join(import.meta.dir, "vectors.json"),
	`${JSON.stringify({ colors: colorCases, modes: modeCases })}\n`,
);
console.log(
	`recorded ${colorCases.length} colour and ${modeCases.length} mode cases`,
);
