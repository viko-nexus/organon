import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import SuperJSON from "superjson";
import { HOST_ID, HOST_PROCEDURES, LOCAL_API_PROCEDURES, ORG_ID } from "./host";

const CLI_ROOT = resolve(import.meta.dir, "../..");
const API_KEY = "sk_live_golden";

export interface GoldenCase {
	/** File under test/golden/, also the case's name. */
	file: string;
	argv: string[];
}

export interface GoldenResult {
	exitCode: number;
	stderr: string;
}

interface SchemaNode {
	path: string[];
	commands: SchemaNode[];
}

/** The compiled CLI, a throwaway HOME with a host manifest, and the fixture host. */
export interface GoldenRig {
	run(argv: string[]): Promise<{ stdout: string } & GoldenResult>;
	/** Procedures the CLI asked for that the fixture host has no answer for. */
	unknown: Set<string>;
	close(): void;
}

function answer(
	procedures: Record<string, unknown>,
	path: string,
	unknown: Set<string>,
) {
	if (!Object.hasOwn(procedures, path)) {
		unknown.add(path);
		return {
			error: SuperJSON.serialize({
				message: `No procedure ${path}`,
				code: -32004,
				data: { code: "NOT_FOUND", httpStatus: 404, path },
			}),
		};
	}
	return { result: { data: SuperJSON.serialize(procedures[path]) } };
}

/** Answers tRPC batch calls, host paths under /trpc and local API paths under /api/trpc. */
function serveFixtureHost(unknown: Set<string>) {
	return Bun.serve({
		port: 0,
		hostname: "127.0.0.1",
		fetch(request) {
			const { pathname, searchParams } = new URL(request.url);
			const [procedures, prefix] = pathname.startsWith("/api/trpc/")
				? [LOCAL_API_PROCEDURES, "/api/trpc/"]
				: [HOST_PROCEDURES, "/trpc/"];
			if (!pathname.startsWith(prefix)) {
				return new Response("Not found", { status: 404 });
			}
			const paths = decodeURIComponent(pathname.slice(prefix.length)).split(
				",",
			);
			const answers = paths.map((path) => answer(procedures, path, unknown));
			return Response.json(searchParams.has("batch") ? answers : answers[0]);
		},
	});
}

// Fixed stand-ins keep JSON output valid after normalisation.
export const GOLDEN_PORT = 45678;
export const GOLDEN_PID = 4242;

export async function startRig(): Promise<GoldenRig> {
	const dir = mkdtempSync(join(tmpdir(), "organon-cli-golden-"));
	const bin = join(dir, "organon");
	const compile = Bun.spawnSync(
		[process.execPath, join(import.meta.dir, "compile.ts"), CLI_ROOT, bin],
		{ cwd: CLI_ROOT, stdout: "ignore", stderr: "pipe" },
	);
	if (compile.exitCode !== 0) {
		rmSync(dir, { recursive: true, force: true });
		throw new Error(`The CLI did not compile: ${compile.stderr.toString()}`);
	}

	// The CLI trusts a manifest only when its pid runs a command named organon-host.
	const fakeHost = Bun.spawn(
		["/bin/bash", "-c", "exec -a organon-host /bin/sleep 600"],
		{ stdin: "ignore", stdout: "ignore", stderr: "ignore" },
	);
	const unknown = new Set<string>();
	const server = serveFixtureHost(unknown);
	const endpoint = `http://127.0.0.1:${server.port}`;
	const home = join(dir, "home");
	const appHome = join(home, ".organon");
	mkdirSync(join(appHome, "host", ORG_ID), { recursive: true });
	writeFileSync(
		join(appHome, "host", ORG_ID, "manifest.json"),
		JSON.stringify({
			pid: fakeHost.pid,
			endpoint,
			authToken: "host-token",
			startedAt: 1_767_225_600_000,
			organizationId: ORG_ID,
		}),
	);

	// One installed plugin skill, for `skills list`.
	mkdirSync(join(appHome, "plugins"), { recursive: true });
	writeFileSync(
		join(appHome, "plugins", "installed_plugins.json"),
		JSON.stringify({
			version: 1,
			plugins: [
				{
					name: "golden",
					marketplace: "golden-market",
					version: "1.0.0",
					installedAt: "2026-01-01T00:00:00.000Z",
					enabled: true,
				},
			],
		}),
	);
	mkdirSync(join(home, ".agents", "skills", "golden-review"), {
		recursive: true,
	});
	writeFileSync(
		join(home, ".agents", "skills", "golden-review", "SKILL.md"),
		"---\nname: review\ndescription: Review a diff before a PR\n---\n",
	);

	// Only what the CLI reads: no agent variables, which turn --json on.
	const env = {
		PATH: "/usr/bin:/bin",
		HOME: home,
		ORGANON_HOME_DIR: appHome,
		ORGANON_API_URL: endpoint,
		ORGANON_API_KEY: API_KEY,
		ORGANON_ORGANIZATION_ID: ORG_ID,
		HOST_CLIENT_ID: HOST_ID,
		TZ: "UTC",
		LANG: "C",
		NO_COLOR: "1",
	};

	const normalise = (text: string) =>
		text
			.replaceAll(endpoint, `http://127.0.0.1:${GOLDEN_PORT}`)
			.replaceAll(`"port": ${server.port}`, `"port": ${GOLDEN_PORT}`)
			.replaceAll(appHome, "<organon-home>")
			.replaceAll(home, "<home>")
			.replaceAll(dir, "<tmp>")
			.replaceAll(`"pid": ${fakeHost.pid}`, `"pid": ${GOLDEN_PID}`)
			.replaceAll(`pid ${fakeHost.pid}`, `pid ${GOLDEN_PID}`)
			.replace(/"uptimeSec": \d+/g, '"uptimeSec": 0')
			.replace(/, up [^)]+\)/g, ", up <uptime>)");

	return {
		unknown,
		async run(argv) {
			const child = Bun.spawn([bin, ...argv], {
				cwd: home,
				env,
				stdin: "ignore",
				stdout: "pipe",
				stderr: "pipe",
			});
			const [stdout, stderr, exitCode] = await Promise.all([
				new Response(child.stdout).text(),
				new Response(child.stderr).text(),
				child.exited,
			]);
			return {
				stdout: normalise(stdout),
				stderr: normalise(stderr),
				exitCode,
			};
		},
		close() {
			server.stop(true);
			fakeHost.kill();
			rmSync(dir, { recursive: true, force: true });
		},
	};
}

/** Every command and group in the schema, parents first. */
export function commandPaths(schema: { commands: SchemaNode[] }): string[][] {
	const paths: string[][] = [];
	const walk = (node: SchemaNode) => {
		paths.push(node.path);
		for (const child of node.commands) walk(child);
	};
	for (const node of schema.commands) walk(node);
	return paths;
}

export const helpFile = (path: string[]) =>
	`help/${path.length ? path.join(".") : "organon"}.txt`;

/** Runs every case, a few at a time, and returns each file's bytes and result. */
export async function runCases(
	rig: GoldenRig,
	cases: GoldenCase[],
	concurrency = 8,
): Promise<Map<string, { stdout: string } & GoldenResult>> {
	const results = new Map<string, { stdout: string } & GoldenResult>();
	let next = 0;
	const worker = async () => {
		while (next < cases.length) {
			const item = cases[next++] as GoldenCase;
			results.set(item.file, await rig.run(item.argv));
		}
	};
	await Promise.all(Array.from({ length: concurrency }, worker));
	return results;
}
