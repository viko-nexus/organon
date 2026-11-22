// Test vectors for app-rs/crates/host/src/fuzzy.rs, written by the TypeScript original
// (app/packages/workspace-fs/src/fuzzy-scorer.ts). Run from the repository root:
//
//   bun run app-rs/scripts/fuzzy-vectors.ts [out.json]
//
// The default output is app-rs/crates/host/tests/fuzzy_vectors.json. Every random choice
// comes from a fixed seed, so a run on the same tree writes the same file.

import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	compareItemsByFuzzyScore,
	type IItemAccessor,
	type IItemScore,
	type IPreparedQueryPiece,
	prepareQuery,
	scoreFuzzy,
	scoreItemFuzzy,
} from "../../app/packages/workspace-fs/src/fuzzy-scorer.ts";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const outPath =
	process.argv[2] ?? path.join(repoRoot, "app-rs/crates/host/tests/fuzzy_vectors.json");

// --- Index entries, as search.ts builds them -------------------------------

// normalizePathForGlob and createSearchIndexEntry from search.ts (not exported there).
function normalizePathForGlob(input: string): string {
	let normalized = input.replace(/\\/g, "/");
	if (normalized.startsWith("./")) normalized = normalized.slice(2);
	if (normalized.startsWith("/")) normalized = normalized.slice(1);
	return normalized;
}

interface Entry {
	relativePath: string;
	name: string;
	description: string | undefined;
}

function createEntry(relativePath: string): Entry {
	const normalizedRelativePath = normalizePathForGlob(relativePath);
	const name = path.basename(normalizedRelativePath);
	const dir = normalizedRelativePath.slice(0, -(name.length + 1));
	return {
		relativePath: normalizedRelativePath,
		name,
		description: dir || undefined,
	};
}

// searchEntryAccessor from search.ts.
const accessor: IItemAccessor<Entry> = {
	getItemLabel: (item) => item.name,
	getItemDescription: (item) => item.description,
	getItemPath: (item) => item.relativePath,
};

// --- Deterministic randomness ---------------------------------------------

function mulberry32(seed: number): () => number {
	let a = seed >>> 0;
	return () => {
		a = (a + 0x6d2b79f5) >>> 0;
		let t = a;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}
const rng = mulberry32(0x5eed_f022);
const int = (n: number) => Math.floor(rng() * n);
const pick = <T>(list: readonly T[]): T => list[int(list.length)] as T;

/** Code-point slices, so no vector string holds a lone surrogate (Rust's `str` cannot). */
const cps = (s: string) => Array.from(s);
function substring(s: string, min: number, max: number): string {
	const c = cps(s);
	if (c.length === 0) return "";
	const length = Math.min(c.length, min + int(max - min + 1));
	const start = int(c.length - length + 1);
	return c.slice(start, start + length).join("");
}
function subsequence(s: string, count: number): string {
	const c = cps(s);
	const chosen = new Set<number>();
	while (chosen.size < Math.min(count, c.length)) chosen.add(int(c.length));
	return [...chosen]
		.sort((a, b) => a - b)
		.map((i) => c[i])
		.join("");
}
function randomCase(s: string): string {
	return cps(s)
		.map((ch) => (rng() < 0.5 ? ch.toUpperCase() : ch.toLowerCase()))
		.join("");
}

// --- Items ----------------------------------------------------------------

const gitFiles = execFileSync("git", ["-C", path.join(repoRoot, "app"), "ls-files"], {
	encoding: "utf8",
	maxBuffer: 64 * 1024 * 1024,
})
	.split("\n")
	.filter(Boolean);

const SAMPLE = 380;
const stride = Math.max(1, Math.floor(gitFiles.length / SAMPLE));
const sampled = new Set<string>();
for (let i = 0; i < gitFiles.length && sampled.size < SAMPLE; i += stride) {
	sampled.add(gitFiles[i] as string);
}
for (const must of [
	"README.md",
	"apps/desktop/src/main/index.ts",
	"packages/workspace-fs/src/fuzzy-scorer.ts",
	"packages/workspace-fs/src/search.ts",
]) {
	if (gitFiles.includes(must)) sampled.add(must);
}

const syntheticPaths = [
	"docs/Straße/Größe.md",
	"docs/ä/äöü.txt",
	"src/İstanbul/İzmir.ts",
	"src/KİLİT/Kİ.ts",
	"assets/😀/face😀.png",
	"assets/emoji/👍🏽thumbs.svg",
	"docs/ΟΔΟΣ.md",
	"docs/ΣΑΣ/σας.txt",
	"docs/日本語/ファイル.md",
	"docs/ﬁle.txt",
	// Cache keys collide: "foo" + "src" and "foos" + "rc" are both "foosrc".
	"src/foo",
	"rc/foos",
	// Same length labels and folders: the order falls through to compareAnything.
	"punct/a-b.md",
	"punct/a_b.md",
	"punct/a.b.md",
	"punct/a b.md",
	"punct/a1b.md",
	"punct/aäb.md",
	"punct/AxB.md",
	"punct/abc.md",
	"mixedcase/Notes.TXT",
	"mixedcase/notes.txt",
	"x/y",
	"a",
	".env",
	"Makefile",
	"packages/very/deep/nested/directory/structure/that/goes/on/and/on/with/many/segments/file-name-that-is-quite-long-indeed.test.tsx",
	"docs/My Documents/Read Me.md",
	"docs/it's/\"quoted\".md",
	"docs/c:d/e.md",
	"src/camelCaseFileName.ts",
	"src/HTTPServerConfig.ts",
	"src/snake_case_file_name.py",
	"src/kebab-case-file-name.css",
	"src/.hidden/dot.file.name.ts",
];

const entries: Entry[] = [...sampled, ...syntheticPaths].map(createEntry);

// --- Queries --------------------------------------------------------------

function initials(label: string): string {
	let out = "";
	const c = cps(label);
	c.forEach((ch, i) => {
		const prev = c[i - 1];
		if (i === 0 || /[-_.\s/]/.test(prev ?? "") || /[A-Z]/.test(ch)) out += ch;
	});
	return out.replace(/[-_.\s/]/g, "");
}
function camelPieces(label: string): string[] {
	return label.split(/[-_.\s]+|(?=[A-Z])/).filter(Boolean);
}
function typo(s: string): string {
	const c = cps(s);
	if (c.length < 3) return `${s}x`;
	const i = int(c.length - 1);
	if (rng() < 0.5) {
		[c[i], c[i + 1]] = [c[i + 1] as string, c[i] as string];
	} else {
		c.splice(i, 1);
	}
	return c.join("");
}

const fixedQueries = [
	"fuzzy", "scorer", "fuzzy-scorer", "fuzzyscorer", "FuzzyScorer", "fs", "FS", "fst",
	"src/fuzzy", "workspace-fs/src", "packages/workspace-fs/src/fuzzy-scorer.ts",
	"packages\\workspace-fs\\src\\fuzzy-scorer.ts", "fuzzy scorer", "scorer fuzzy",
	'"fuzzy"', '"fuzzy scorer"', '"fuzz', '"', '""', "fuzzy*", "*.ts", "fuzz…", "fuzzy#",
	"#", "a#", "##", "index", "index.ts", "INDEX", "idx", "test", ".ts", "ts", "tsx",
	"json", "package.json", "readme", "README.md", "zzqx", "qqqqqq", "xyzzy plugh",
	"ä", "Ä", "straße", "STRASSE", "strasse", "größe", "İ", "i̇", "izmir", "İzmir", "kİ",
	"😀", "face😀", "👍", "ΟΔΟΣ", "οδος", "σας", "ΣΑΣ", "日本", "ファイル", "a b", "a  b",
	" a", "a ", "  ", " ", "", "/", "\\", "./src", "src/", "/src", "a-b", "a_b", "a.b",
	"notes", "NOTES.TXT", "foo", "foos", "src/foo", "it's", "c:d", "my doc", "read me",
	"x/y", "a", ".env", "makefile", "deep/file", "pkg/desk/main", "desktop main",
	"main desktop src", "renderer store", "use", "Use", "hook", "uS", "tRpc", "ccfn",
	"HTTPSC", "httpserver", "snake_case", "kebab case", "e", "md", "a/b", "docs/",
];

const derivedKinds = [
	(e: Entry) => substring(e.name, 2, 6),
	(e: Entry) => cps(e.name).slice(0, 1 + int(5)).join(""),
	(e: Entry) => initials(e.name),
	(e: Entry) => pick(camelPieces(e.name)) ?? e.name,
	(e: Entry) =>
		`${e.description?.split("/").pop() ?? ""}/${cps(e.name).slice(0, 4).join("")}`,
	(e: Entry) => `${pick(e.relativePath.split("/"))} ${substring(e.name, 2, 5)}`,
	(e: Entry) => typo(e.name),
	(e: Entry) => randomCase(substring(e.name, 3, 8)),
	(e: Entry) => e.relativePath,
	(e: Entry) => e.relativePath.replace(/\//g, "\\"),
	(e: Entry) => `"${substring(e.name, 2, 6)}"`,
	(e: Entry) => `${substring(e.relativePath, 3, 10)}*`,
	(e: Entry) => subsequence(e.relativePath, 4 + int(6)),
	(e: Entry) => e.name.toUpperCase(),
	(e: Entry) => `${substring(e.name, 1, 3)} ${substring(e.name, 1, 3)} ${substring(e.name, 1, 3)}`,
];

const derivedQueries: string[] = [];
for (let i = 0; i < 75; i++) {
	const kind = derivedKinds[i % derivedKinds.length] as (e: Entry) => string;
	derivedQueries.push(kind(pick(entries)));
}

const itemQueries = [...new Set([...fixedQueries, ...derivedQueries])];

// --- Encoders -------------------------------------------------------------

type Flat = number[] | null;
const flat = (m: IItemScore["labelMatch"]): Flat =>
	m === undefined ? null : m.flatMap((x) => [x.start, x.end]);

function piece(p: IPreparedQueryPiece) {
	return {
		original: p.original,
		originalLowercase: p.originalLowercase,
		pathNormalized: p.pathNormalized,
		normalized: p.normalized,
		normalizedLowercase: p.normalizedLowercase,
		expectContiguousMatch: p.expectContiguousMatch,
	};
}
function prepared(query: string) {
	const q = prepareQuery(query);
	return {
		...piece(q),
		containsPathSeparator: q.containsPathSeparator,
		values: q.values === undefined ? null : q.values.map(piece),
	};
}

// --- prepareQuery cases ---------------------------------------------------

const extraPrepare = [
	" fuzzy scorer ", '"a b" c', "a\t b", "a\u00a0b", "a\u3000b", "a\u2028b", "*", "…",
	'"*"', "a\\b c\\d", "a#b#", "a #", "# a", "\ufeffx", "x\u180ey", "x\u0085y",
	"\"quoted\" \"pieces\"", "a*b…c\"d", "C:\\Users\\x", "ΟΔΟΣ ΣΑΣ",
];
const prepareCases = [...new Set([...itemQueries, ...extraPrepare])].map((q) => ({
	query: q,
	prepared: prepared(q),
}));

// --- scoreFuzzy cases -----------------------------------------------------

const unicodeTargets = [
	"İzmir.ts", "src/İstanbul/İzmir.ts", "Kİ.ts", "KİLİT", "Straße.md", "STRASSE",
	"face😀.png", "assets/😀/face😀.png", "👍🏽thumbs.svg", "ΟΔΟΣ.md", "ΟΔΟΣ", "σας.txt",
	"日本語/ファイル.md", "äöü.txt", "ÄÖÜ", "ﬁle.txt", "Ǆemal", "ǅ", "ΑΣ b", "x\u0130y",
];
const contentLines = [
	"export function scoreFuzzy(target: string, query: string)",
	"const queryLower = query.toLowerCase();",
	"import { prepareQuery } from './fuzzy-scorer';",
	"// TODO: fix the camelCase bonus",
	"fn main() { println!(\"hello\"); }",
];

function targetFor(): string {
	const r = rng();
	const e = pick(entries);
	if (r < 0.35) return e.name;
	if (r < 0.65) return e.relativePath;
	if (r < 0.8) return `${e.name} ${pick(contentLines)}`;
	if (r < 0.95) return pick(unicodeTargets);
	return pick(["", "a", "/", "\\", "A/B\\c", "aaaaaaaaaa", "AbCdEf"]);
}
function queryFor(target: string): string {
	const r = rng();
	if (r < 0.35) return pick(itemQueries);
	if (r < 0.6) return randomCase(substring(target, 1, 8));
	if (r < 0.8) return subsequence(target, 1 + int(6));
	if (r < 0.9) return pick(["a", "z", "/", "\\", "_", ".", "ab", "aaa", "AB", "s/a"]);
	return substring(pick(unicodeTargets), 1, 4);
}
function queryLowerFor(query: string): string {
	const r = rng();
	if (r < 0.92) return query.toLowerCase();
	if (r < 0.94) return query;
	if (r < 0.96) return cps(query.toLowerCase()).slice(0, -1).join("");
	if (r < 0.98) return query.toUpperCase();
	return "";
}

const fuzzyCases: [string, string, string, boolean, number, number[]][] = [];
for (let i = 0; i < 3000; i++) {
	const target = targetFor();
	const query = queryFor(target);
	const queryLower = queryLowerFor(query);
	const allow = rng() < 0.5;
	const [score, positions] = scoreFuzzy(target, query, queryLower, allow);
	fuzzyCases.push([target, query, queryLower, allow, score, positions]);
}

// --- scoreItemFuzzy and the searchFiles order -----------------------------

const queryCases = [];
let itemScoreCount = 0;
const runs: [string, boolean][] = [
	...itemQueries.map((q): [string, boolean] => [q, true]),
	...itemQueries.filter((_, i) => i % 4 === 0).map((q): [string, boolean] => [q, false]),
];
for (const [query, allow] of runs) {
	const q = prepareQuery(query);
	const scores: number[] = [];
	const matches: [number, Flat, Flat][] = [];
	entries.forEach((entry, index) => {
		// A fresh cache per call: the scorer itself, nothing remembered.
		const s = scoreItemFuzzy(entry, q, allow, accessor, {});
		scores.push(s.score);
		if (s.score !== 0) {
			matches.push([index, flat(s.labelMatch), flat(s.descriptionMatch)]);
		} else if (s.labelMatch !== undefined || s.descriptionMatch !== undefined) {
			throw new Error(`score 0 with matches: ${query} ${entry.relativePath}`);
		}
		itemScoreCount++;
	});

	// searchFiles: one cache, score every item, keep score > 0, sort with the comparator.
	const cache = {};
	const scored: { index: number; item: Entry; score: number }[] = [];
	entries.forEach((item, index) => {
		const s = scoreItemFuzzy(item, q, allow, accessor, cache);
		if (s.score > 0) scored.push({ index, item, score: s.score });
	});
	scored.sort((a, b) => compareItemsByFuzzyScore(a.item, b.item, q, allow, accessor, cache));

	// The same without a shared cache, which differs only where cache keys collide.
	const uncached = entries
		.map((item, index) => ({ index, item }))
		.filter(({ item }) => scoreItemFuzzy(item, q, allow, accessor, {}).score > 0)
		.sort((a, b) => compareItemsByFuzzyScore(a.item, b.item, q, allow, accessor, {}));

	queryCases.push({
		query,
		allow,
		scores,
		matches,
		order: scored.map((s) => s.index),
		orderScores: scored.map((s) => s.score),
		orderUncached: uncached.map((s) => s.index),
	});
}

// --- JavaScript string behaviour the port leans on ------------------------

const lowercase: [string, string][] = [];
for (let cp = 0; cp <= 0x10ffff; cp++) {
	if (cp >= 0xd800 && cp <= 0xdfff) continue;
	const s = String.fromCodePoint(cp);
	if (s.toLowerCase() !== s) lowercase.push([s, s.toLowerCase()]);
}
for (const s of ["ΟΔΟΣ", "ΟΔΟΣ.md", "ΣΑΣ", "Σ", "AΣ", "AΣ b", "AΣ'", "AΣ'B", "ΑΣ.ΣΑ", "İSTANBUL"]) {
	lowercase.push([s, s.toLowerCase()]);
}

const localeOrder = [
	...new Set([
		...entries.map((e) => e.name.toLowerCase()),
		...entries.map((e) => (e.description ?? "").toLowerCase()),
	]),
].sort((a, b) => a.localeCompare(b));

// --- Write ----------------------------------------------------------------

const lines = (rows: unknown[]) => rows.map((r) => JSON.stringify(r)).join(",\n");
const out = `{
"items": [
${lines(entries.map((e) => [e.name, e.description ?? null, e.relativePath]))}
],
"prepare": [
${lines(prepareCases)}
],
"fuzzy": [
${lines(fuzzyCases)}
],
"queries": [
${lines(queryCases)}
],
"lowercase": [
${lines(lowercase)}
],
"localeOrder": [
${lines(localeOrder)}
]
}
`;
writeFileSync(outPath, out);

console.log(
	`${entries.length} items, ${prepareCases.length} prepareQuery, ${fuzzyCases.length} scoreFuzzy, ` +
		`${itemScoreCount} scoreItemFuzzy, ${queryCases.length} sorted orders ` +
		`(${queryCases.reduce((n, q) => n + q.order.length, 0)} ranked items), ` +
		`${lowercase.length} toLowerCase, ${localeOrder.length} localeCompare -> ${path.relative(process.cwd(), outPath)}`,
);
