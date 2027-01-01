import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import {
	mkdirSync,
	readdirSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { dirname, join, relative } from "node:path";
import SuperJSON from "superjson";
import { COMMAND_CASES } from "./cases";
import {
	commandPaths,
	type GoldenCase,
	type GoldenResult,
	type GoldenRig,
	helpFile,
	runCases,
	startRig,
} from "./harness";
import { HOST_PROCEDURES, LOCAL_API_PROCEDURES } from "./host";

// GOLDEN_UPDATE=1 bun test test/golden rewrites the fixtures; see README.md.
const UPDATE = process.env.GOLDEN_UPDATE === "1";
const ROOT = import.meta.dir;
const RESULTS_FILE = "results.json";
const OWN_FILES = new Set([
	"README.md",
	"cases.ts",
	"compile.ts",
	"golden.test.ts",
	"harness.ts",
	"host.ts",
]);

let rig: GoldenRig;
const results = new Map<string, { argv: string[] } & GoldenResult>();
const produced = new Set<string>();

function filesOnDisk(dir = ROOT): string[] {
	return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
		const path = join(dir, entry.name);
		if (entry.isDirectory()) return filesOnDisk(path);
		const file = relative(ROOT, path);
		return OWN_FILES.has(file) ? [] : [file];
	});
}

function check(file: string, actual: string) {
	produced.add(file);
	const path = join(ROOT, file);
	if (UPDATE) {
		mkdirSync(dirname(path), { recursive: true });
		writeFileSync(path, actual);
		return;
	}
	let expected: string | null = null;
	try {
		expected = readFileSync(path, "utf8");
	} catch {}
	expect(expected === null ? `missing fixture ${file}` : actual).toBe(
		expected ?? "",
	);
}

async function runAndCheck(cases: GoldenCase[]) {
	for (const [file, result] of await runCases(rig, cases)) {
		const argv = cases.find((item) => item.file === file)?.argv ?? [];
		results.set(file, {
			argv,
			exitCode: result.exitCode,
			stderr: result.stderr,
		});
		check(file, result.stdout);
	}
}

// At load, not in beforeAll: compiling the CLI can pass the 5 s hook timeout on a busy machine.
rig = await startRig();

beforeAll(() => {
	if (UPDATE) {
		for (const file of filesOnDisk()) rmSync(join(ROOT, file));
	}
});

afterAll(() => rig?.close());

describe("CLI golden fixtures", () => {
	test("schema and --help of every command", async () => {
		const schema = await rig.run(["schema"]);
		expect(schema.exitCode).toBe(0);
		check("schema.json", schema.stdout);
		const paths = [[], ...commandPaths(JSON.parse(schema.stdout))];
		await runAndCheck(
			paths.map((path) => ({
				file: helpFile(path),
				argv: [...path, "--help"],
			})),
		);
	});

	test("local and host command output", async () => {
		await runAndCheck(COMMAND_CASES);
		expect([...rig.unknown].sort()).toEqual([]);
	});

	// The Rust CLI's tests serve these bytes, so both CLIs read the same answers.
	test("the canned answers as the wire carries them", () => {
		const wire = (procedures: Record<string, unknown>) =>
			Object.fromEntries(
				Object.entries(procedures).map(([path, value]) => [
					path,
					SuperJSON.serialize(value),
				]),
			);
		check(
			"host.json",
			`${JSON.stringify({ localApi: wire(LOCAL_API_PROCEDURES), host: wire(HOST_PROCEDURES) }, null, "\t")}\n`,
		);
	});

	test("exit codes and stderr, and no stale fixtures", () => {
		const ordered = Object.fromEntries(
			[...results.entries()].sort(([a], [b]) => a.localeCompare(b)),
		);
		check(RESULTS_FILE, `${JSON.stringify(ordered, null, "\t")}\n`);
		expect(filesOnDisk().sort()).toEqual([...produced].sort());
	});
});
