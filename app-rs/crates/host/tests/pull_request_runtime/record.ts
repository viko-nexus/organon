// Records what host-service's pull request runtime does with scenario.json: the database after
// each step, the GitHub calls it made, and its hold. The Rust runtime's test replays the same
// scenario and must match recording.json (phase 13 step 6-4c-1).
//
//   cd app/packages/host-service && bun ../../../app-rs/crates/host/tests/pull_request_runtime/record.ts

import { Database } from "bun:sqlite";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import * as schema from "../../../../../app/packages/host-service/src/db/schema";
import { PullRequestRuntimeManager } from "../../../../../app/packages/host-service/src/runtime/pull-requests/pull-requests";

const here = import.meta.dir;
const scenario = JSON.parse(readFileSync(join(here, "scenario.json"), "utf8"));

const sqlite = new Database(":memory:");
sqlite.exec("PRAGMA foreign_keys = ON;");
const db = drizzle(sqlite, { schema });
migrate(db, {
	migrationsFolder: resolve(here, "../../../../../app/packages/host-service/drizzle"),
});
seed(sqlite, scenario);

type Answer = { body?: unknown; error?: { stderr: string; exitCode: number } };
const answers = new Map<string, Answer>();
for (const answer of scenario.gh) answers.set(JSON.stringify(answer.args), answer);
let calls: string[] = [];
// Whether the step fell back to the API: how many requests that takes differs by design.
let usedApi = false;

const execGh = async (args: string[]) => {
	const plain: string[] = [];
	let include = false;
	for (let i = 0; i < args.length; i++) {
		if (args[i] === "--include") include = true;
		else if (args[i] === "--header") i++;
		else plain.push(args[i] as string);
	}
	calls.push(`gh ${plain.join(" ")}`);
	const answer = answers.get(JSON.stringify(plain));
	if (!answer) throw new Error(`no canned answer for gh ${plain.join(" ")}`);
	if (answer.error) {
		throw Object.assign(
			new Error(`Command failed: gh ${args.join(" ")}\n${answer.error.stderr}`),
			{ stderr: answer.error.stderr, stdout: "", code: answer.error.exitCode },
		);
	}
	// execGh's answer: JSON parsed, or the trimmed text when it is not JSON (headers first).
	return include
		? `HTTP/2.0 200 OK\nContent-Type: application/json\n\n${JSON.stringify(answer.body)}`
		: answer.body;
};

const gone = new Set<string>(scenario.gone.map((id: string) => `/w/${id}`));
const refs = new Map<string, unknown>();
for (const w of scenario.workspaces) refs.set(`/w/${w.id}`, toRefs(w.refs));

const manager = new PullRequestRuntimeManager({
	db: db as never,
	execGh: execGh as never,
	git: (async () => ({
		raw: async () => `origin/${scenario.defaultBranch}\n`,
	})) as never,
	github: (async () => {
		usedApi = true;
		throw Object.assign(new Error("no API in the recording"), { status: 500 });
	}) as never,
	gitWatcher: { onChanged: () => () => {} } as never,
	readWorkspaceRefs: async (path) => refs.get(path) as never,
	worktreeExists: (path) => !gone.has(path),
});
const runtime = manager as unknown as {
	syncWorkspaceBranches(): Promise<void>;
	refreshEligibleProjects(): Promise<void>;
};

console.warn = () => {};
const recording = [];
for (const step of scenario.steps) {
	calls = [];
	usedApi = false;
	switch (step.do) {
		case "syncAll":
			await runtime.syncWorkspaceBranches();
			break;
		case "sweep":
			await runtime.refreshEligibleProjects();
			break;
		case "unlink":
			manager.unlinkWorkspacePullRequest(step.id);
			break;
		case "refresh":
			await manager.refreshPullRequestsByWorkspaces(step.ids);
			break;
		case "checkout":
			await manager.linkWorkspaceToCheckoutPullRequest({
				workspaceId: step.workspaceId,
				projectId: "p1",
				pullRequest: step.pullRequest,
			});
			break;
		case "gh":
			answers.set(JSON.stringify(step.args), step);
			break;
		default:
			throw new Error(`unknown step ${step.do}`);
	}
	recording.push({ step: step.do, ...(await snapshot()) });
}
manager.stop();
writeFileSync(join(here, "recording.json"), `${JSON.stringify(recording, null, 1)}\n`);
console.log(`recorded ${recording.length} steps`);

function toRefs(r: { branch: string; headSha: string; upstream: string[] | null }) {
	return {
		branch: r.branch,
		headSha: r.headSha,
		upstream: r.upstream
			? { owner: r.upstream[0], name: r.upstream[1], branch: r.upstream[2] }
			: null,
	};
}

function seed(sqlite: Database, s: typeof scenario) {
	sqlite.run(
		"insert into projects (id, repo_path, created_at, repo_provider, repo_owner, repo_name, repo_url, remote_name) values ('p1', '/repo', 1, 'github', 'acme', 'web', 'https://github.com/acme/web', 'origin')",
	);
	for (const p of s.pullRequests) {
		sqlite.run(
			"insert into pull_requests (id, project_id, repo_provider, repo_owner, repo_name, pr_number, url, title, state, is_draft, head_branch, head_sha, review_decision, checks_status, checks_json, created_at, updated_at) values (?, 'p1', 'github', 'acme', 'web', ?, ?, 'stored', ?, 0, ?, ?, ?, ?, ?, 1, 1)",
			[
				p.id,
				p.number,
				`https://github.com/acme/web/pull/${p.number}`,
				p.state,
				p.headBranch,
				p.headSha,
				p.reviewDecision ?? null,
				p.checksStatus ?? "none",
				p.checksJson ?? "[]",
			],
		);
	}
	for (const w of s.workspaces) {
		const [owner, repo, branch] = w.upstream ?? [null, null, null];
		sqlite.run(
			"insert into workspaces (id, project_id, worktree_path, branch, created_at, head_sha, upstream_owner, upstream_repo, upstream_branch, pull_request_id, suppressed_pull_request_id, archived_at) values (?, 'p1', ?, ?, 1, ?, ?, ?, ?, ?, ?, ?)",
			[
				w.id,
				`/w/${w.id}`,
				w.branch,
				w.headSha,
				owner,
				repo,
				branch,
				w.pullRequestId,
				w.suppressedPullRequestId,
				w.archivedAt,
			],
		);
	}
	for (const [workspace, pr] of s.links) {
		sqlite.run(
			"insert into workspace_pull_requests (workspace_id, pull_request_id, linked_at) values (?, ?, 1)",
			[workspace, pr],
		);
	}
}

async function snapshot() {
	const ids = scenario.workspaces.map((w: { id: string }) => w.id).sort();
	const byWorkspaces = (await manager.getPullRequestsByWorkspaces(ids)).map(
		(w) => ({ ...w, lastFetchedAt: w.lastFetchedAt !== null }),
	);
	return {
		workspaces: sqlite
			.query(
				"select w.id, w.branch, w.head_sha, w.upstream_owner, w.upstream_repo, w.upstream_branch, pr.pr_number as pr, sp.pr_number as suppressed from workspaces w left join pull_requests pr on w.pull_request_id = pr.id left join pull_requests sp on w.suppressed_pull_request_id = sp.id order by w.id",
			)
			.all(),
		pullRequests: sqlite
			.query(
				"select pr_number, state, is_draft, title, url, head_branch, head_sha, review_decision, checks_status, checks_json, merged_at, error from pull_requests order by pr_number",
			)
			.all(),
		history: sqlite
			.query(
				"select wpr.workspace_id, pr.pr_number from workspace_pull_requests wpr join pull_requests pr on wpr.pull_request_id = pr.id order by 1, 2",
			)
			.all(),
		byWorkspaces,
		github: manager.getGithubStatus()?.reason ?? null,
		calls: [...calls].sort(),
		usedApi,
	};
}
