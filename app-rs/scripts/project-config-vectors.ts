// Test vectors for app-rs/crates/host/src/project_config.rs, written by the TypeScript original:
// smol-toml 1.9.1 (TOML 1.1) as host-service uses it, parseProjectConfig and
// resolveProjectConfig (app/packages/shared/src/project-config), fromV1Json, and
// JSON.stringify(_, null, 2). Run from the repository root:
//
//   bun run app-rs/scripts/project-config-vectors.ts [out.json]
//
// The default output is app-rs/crates/host/tests/project_config_vectors.json. Run it in a
// checkout whose app/ has node_modules (bun would otherwise fetch the latest smol-toml). Run it
// again when smol-toml or the project-config code changes.

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	fromV1Json,
	getDefaultTerminal,
	parseProjectConfig,
	resolveProjectConfig,
} from "../../app/packages/shared/src/project-config";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
// The smol-toml the shared package resolves, not whatever bun would fetch for this script.
const { parse, TomlDate } = createRequire(
	path.join(root, "app/packages/shared/package.json"),
)("smol-toml") as typeof import("smol-toml");
const out =
	process.argv[2] ?? path.join(root, "app-rs/crates/host/tests/project_config_vectors.json");

/** A parsed TOML value with its JavaScript kind kept: numbers as `String(n)`. */
function tag(value: unknown): unknown {
	if (value instanceof TomlDate) return { date: value.toISOString() };
	if (Array.isArray(value)) return value.map(tag);
	if (typeof value === "number") return { number: Object.is(value, -0) ? "-0" : String(value) };
	if (value && typeof value === "object") {
		return { table: Object.entries(value).map(([k, v]) => [k, tag(v)]) };
	}
	return value;
}

const toml: string[] = [
	"",
	"﻿a = 1",
	"# only a comment\n",
	"a = 1\r\nb = 2\r\n",
	"a = 1\rb = 2",
	'a = "x" # trailing',
	"a = 1 b = 2",
	"a=1\nb =2\nc= 3",
	"a = \"tab\there\"",
	"a = \"ctl\u0001\"",
	"# ctl \u0001\n",
	"a = \"del\u007f\"",
	'a = "\\b\\t\\n\\f\\r\\"\\\\\\e\\x41\\u00e9\\U0001F600"',
	'a = "\\uD800"',
	'a = "\\u00G0"',
	'a = "\\q"',
	'a = "\\x4"',
	"a = 'literal \\n kept'",
	'a = """\nfirst\nsecond"""',
	'a = """\r\nfirst\r\n"""',
	'a = """one \\\n    two \\\n\n   three"""',
	'a = """trailing \\   x"""',
	'a = """quotes ""inside"" ok"""""',
	"a = '''\nliteral\n''''",
	'a = """\u0001"""',
	'a = "unfinished',
	'a = """unfinished',
	'"quoted key" = 1',
	"'literal key' = 2",
	'"" = 3',
	'a."b c".d = 4',
	"a . b . c = 5",
	"a.b = 1\na.c = 2",
	"a.b = 1\na = 2",
	"a = 1\na = 2",
	"a = 1\na.b = 2",
	"café = 1",
	"a-b_c = 1",
	"1234 = 'numeric key'",
	"a. = 1",
	".a = 1",
	"a..b = 1",
	'"""a""" = 1',
	"= 1",
	"a",
	"a =",
	"a = # nothing",
	"[t]\na = 1\n[t.u]\nb = 2",
	"[t]\n[t]",
	"[t.u]\n[t]\n",
	"[t.u]\n[t]\n[t]",
	"[ t . u ]\nx = 1",
	"[t]\nu.v = 1\n[t.u]",
	"[t]\nu.v = 1\n[t.u.w]",
	"a.b.c = 1\n[a]",
	"a.b.c = 1\n[a.b]",
	"a.b.c = 1\n[a.x]",
	"a = {}\n[a]",
	"a = {}\n[a.b]",
	"[[arr]]\nx = 1\n[[arr]]\nx = 2\n[arr.sub]\ny = 3",
	"[[arr]]\n[arr]",
	"[arr]\n[[arr]]",
	"arr = []\n[[arr]]",
	"[[a.b]]\n[a]\nc = 1",
	"[[a.b]]\n[[a]]",
	"[[a]\n",
	"[a]]",
	"[]",
	"[a",
	"t = { a = 1, b.c = 2, 'd' = \"x\" }",
	"t = { a = 1, }",
	"t = {\n  a = 1,\n  b = 2\n}",
	"t = { a = 1 b = 2 }",
	"t = { a = 1, a = 2 }",
	"t = { a.b = 1, a.c = 2 }",
	"t = { a = {b = 1}, a.c = 2 }",
	"t = { a = [1], a.b = 2 }",
	"t = { a = 1, a.b = 2 }",
	"t = { a = 1",
	"t = { # comment\n a = 1 }",
	"a = [1, 2, 3]",
	"a = [\n  1,\n  2, # c\n]",
	"a = [1 2]",
	"a = [1,,2]",
	"a = [,]",
	"a = [[1, 2], ['x'], [{ b = true }]]",
	"a = [1, 'mixed', 2.5, true]",
	"a = [1",
	"a = [" + "[".repeat(20) + "]".repeat(21),
	"a = " + "[".repeat(64) + "]".repeat(64),
	"a = " + "[".repeat(65) + "]".repeat(65),
	"a = " + "[".repeat(1000) + "]".repeat(1000),
	"a = " + "[".repeat(1001) + "]".repeat(1001),
	"a = " + "{b=".repeat(1000) + "1" + "}".repeat(1000),
	"a = " + "{b=".repeat(1001) + "1" + "}".repeat(1001),
	"a = -9223372036854775808",
	"a = 9223372036854775808",
	"a = -9007199254740991\nb = -9007199254740992",
	"a = 0\nb = +0\nc = -0\nd = 7\ne = -7\nf = +7",
	"a = 1_000\nb = 1__000",
	"a = _1",
	"a = 1_",
	"a = 01",
	"a = 0x_1",
	"a = 0xDEAD_beef\nb = 0o755\nc = 0b1101",
	"a = 0xG",
	"a = -0x1",
	"a = 9007199254740991",
	"a = 9007199254740992",
	"a = -9007199254740991",
	"a = 0x1FFFFFFFFFFFFF",
	"a = 0x20000000000000",
	"a = 3.14\nb = -0.01\nc = 5e+22\nd = 1e06\ne = -2E-2\nf = 6.626e-34\ng = 224_617.445_991",
	"a = 1.\n",
	"a = .5",
	"a = 1e",
	"a = 1.e5",
	"a = 1e5.5",
	"a = 1_.5",
	"a = 3000.0",
	"a = 1e400",
	"a = -0.0",
	"a = inf\nb = +inf\nc = -inf\nd = nan\ne = +nan",
	"a = infinity",
	"a = true\nb = false",
	"a = truee",
	"a = TRUE",
	"a = 1979-05-27T07:32:00Z",
	"a = 1979-05-27 07:32:00",
	"a = 1979-05-27",
	"a = 07:32:00",
	"a = 07:32",
	"a = 1979-13-27",
	"a = 25:00:00",
	"a = 12345-01-01",
	"key = 'value'\n\n\n[table]\n\n\nother = 2\n",
	"a = 1\n\t# indented comment\n  b = 2",
	"[t] # comment\na = 1",
	"[t] a = 1",
	"__proto__ = 1\nconstructor = 2",
	"[__proto__]\na = 1",
];

const configs: string[] = [
	"",
	'[setup]\nrun = "bun install"',
	'[setup]\nrun = ["a", "b", "  "]\ncwd = "  sub  "\n[setup.cloud]\nrun = []\n[setup.local]\ncwd = "local"',
	'[install]\nrun = "i"\n[archive]\nrun = ["x"]',
	'[terminals.dev]\nrun = "bun dev"\ndefault = true\n[terminals.web]\nrun = ["a", "b"]\ndefault = true',
	'[terminals.dev]\nrun = "bun dev"\ndefault = true\n[terminals.dev.cloud]\ndefault = false',
	'[terminals.dev]\nrun = ""\ndefault = true\n[terminals.api]\nrun = "x"\ndefault = true\ncwd = " api "',
	"[ports.web]\ndefault = 3000\nlabel = 'Web'\npreview = true\n[ports.api]\ndefault = 3000.0",
	"[ports.web]\ndefault = 0",
	"[ports.web]\ndefault = 65536",
	"[ports.web]\ndefault = 3000.5",
	"[ports.web]\ndefault = inf",
	"[ports.web]\nlabel = 'no default'",
	"[ports.Web]\ndefault = 1",
	"[terminals.1dev]\nrun = 'x'",
	"[terminals.dev]\nrun = 5",
	"[terminals.dev]\nrun = ['a', 1]",
	"[terminals.dev]\ndefault = 'yes'",
	"[terminals.dev]\ncwd = '   '",
	"[terminals.dev]\nunknown = 1",
	"[terminals.dev.local]\ndefault = true\nrun = 'l'\n[terminals.dev.local.deeper]\nx = 1",
	"unknown = 1",
	"[setup]\nrun = 1979-05-27",
	"setup = 'not a table'",
	"terminals = []",
	"[setup.cloud]\ncloud = {}",
	Array.from({ length: 14 }, (_, i) => `[ports.p${i}]\ndefault = ${3000 + i}\npreview = true`).join("\n"),
	Array.from({ length: 13 }, (_, i) => `[ports.p${i}]\ndefault = ${3000 + i}\npreview = true`).join("\n"),
	"[terminals.__proto__]\nrun = 'x'",
	"[setup\n",
];

const locals: Array<[number, string]> = [
	[4, '[terminals.dev]\ndefault = false\n[terminals.extra]\nrun = "e"\ndefault = true'],
	[2, '[setup]\nrun = "local only"\n[setup.local]\nrun = "local env"'],
	[7, "[ports.web]\nlabel = 'Local'\n[ports.new]\ndefault = 9000"],
];

const v1: unknown[] = [
	null,
	[],
	{},
	{ setup: ["a"], teardown: ["t"], run: ["r"], cwd: " c " },
	{ start: ["s"] },
	{ setup: [], run: ["one"] },
	{ run: ["a", "b"], ports: [3000, 0, 70000, 3000.5, "x", 4000] },
	{ setup: ["a", 1, "b"], cwd: "   " },
	{ run: [] },
];

const numbers = [
	0, -0, 1, -1, 0.1, 1e21, 1e-7, 1e-6, 123456789012345680000, 5e-324,
	1.7976931348623157e308, 1.5e300, 9007199254740993, 2 ** 53, 0.000001234, 1234.5678, 100,
];

/** Deeper than serde_json reads by default: the value is left out, only that it parsed. */
const DEEP = 100;

function nesting(text: string): number {
	let depth = 0;
	let max = 0;
	for (const c of text) {
		if (c === "[" || c === "{") max = Math.max(max, ++depth);
		else if (c === "]" || c === "}") depth = Math.max(0, depth - 1);
	}
	return max;
}

function result(text: string) {
	try {
		const value = parse(text);
		return { ok: nesting(text) > DEEP ? "deep" : tag(value) };
	} catch (error) {
		const e = error as { message: string; line?: number; column?: number };
		return { error: e.message.split("\n")[0], line: e.line, column: e.column };
	}
}

function configResult(text: string) {
	const parsed = parseProjectConfig(text);
	return parsed.ok ? { ok: parsed.config } : { errors: parsed.errors };
}

function resolved(base: string, local: string | null) {
	const b = parseProjectConfig(base);
	const l = local === null ? null : parseProjectConfig(local);
	if (!b.ok || (l && !l.ok)) return null;
	return Object.fromEntries(
		(["local", "cloud"] as const).map((environment) => {
			const r = resolveProjectConfig({
				base: b.config,
				local: l?.ok ? l.config : null,
				environment,
			});
			return [environment, { resolved: r, defaultTerminal: getDefaultTerminal(r) }];
		}),
	);
}

const data = {
	toml: toml.map((text) => ({ text, ...result(text) })),
	configs: configs.map((text) => ({
		text,
		...configResult(text),
		resolved: resolved(text, null),
	})),
	locals: locals.map(([base, local]) => ({
		base: configs[base],
		local,
		resolved: resolved(configs[base] as string, local),
	})),
	v1: v1.map((json) => ({ json, config: fromV1Json(json) })),
	stringify: [
		...numbers.map((n) => ({ value: n, json: JSON.stringify(n, null, 2) })),
		{
			value: { b: [1, { c: "x" }, []], 2: {}, a: null, 1: "one", t: true },
			json: JSON.stringify({ b: [1, { c: "x" }, []], 2: {}, a: null, 1: "one", t: true }, null, 2),
		},
	],
};
writeFileSync(out, `${JSON.stringify(data, null, "\t")}\n`);
console.log(
	`${data.toml.length} toml, ${data.configs.length} configs, ${data.locals.length} locals, ${data.v1.length} v1, ${data.stringify.length} stringify, to ${out}`,
);
