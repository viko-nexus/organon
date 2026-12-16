import { randomUUID } from "node:crypto";
import { presetForAnyHarness } from "@organon/chat/core";
import type { DurableEnvelope } from "@organon/chat/protocol";
import type { ChatRuntime } from "@organon/chat-runtime";
import { appendFeatureEvent } from "@organon/shared/feature-events";
import { eq } from "drizzle-orm";
import type { HostDb } from "../db";
import { workspaces } from "../db/schema";
import { resolveHostAgentConfig } from "../terminal-agents/agent-config";
import { suggestionSafeArgs } from "../trpc/router/prompt-suggestions/suggestion";
import { defaultAccountAtLimit } from "../trpc/router/usage/usage";
import { resolveNonInteractiveCommand } from "../trpc/router/workspace-creation/utils/ai-workspace-names";
import { runHeadlessAgent } from "../trpc/router/workspace-creation/utils/headless-agent";
import {
	approvalReason,
	buildReviewPrompt,
	buildTranscript,
	createTurnCounter,
	nearDuplicate,
	type Proposal,
	parseProposals,
	transcriptLines,
} from "./review";
import {
	createMemoryStore,
	type MemoryScope,
	type MemoryStore,
	type WriteResult,
} from "./store";

const REVIEW_TIMEOUT_MS = 90_000;
const PAGE_LIMIT = 500;
const MAX_PAGES = 4;

export function projectIdForScope(db: HostDb, scopeId: string): string | null {
	return (
		db
			.select({ projectId: workspaces.projectId })
			.from(workspaces)
			.where(eq(workspaces.id, scopeId))
			.get()?.projectId ?? null
	);
}

function readEnvelopes(
	runtime: ChatRuntime,
	sessionId: string,
): DurableEnvelope[] {
	const pages: DurableEnvelope[][] = [];
	let before: DurableEnvelope["cursor"] | undefined;
	for (let index = 0; index < MAX_PAGES; index += 1) {
		const page = runtime.commands.getItems({
			sessionId,
			before,
			limit: PAGE_LIMIT,
		});
		if (!page.ok) break;
		pages.unshift(page.envelopes);
		if (!page.nextBefore) break;
		before = page.nextBefore;
	}
	return pages.flat();
}

export type ReviewOutcome = {
	added: string[];
	updated: number;
	rejected: number;
};

/** A busy lock or a bad file fails one write, not the rest of the review. */
function writeQuietly(write: () => WriteResult): WriteResult {
	try {
		return write();
	} catch (error) {
		console.warn("[memory] could not apply a proposal", error);
		return { ok: false, error: String(error) };
	}
}

/** Apply new proposals only; the legacy approval queue is not used or modified here. */
export function applyProposals(
	store: MemoryStore,
	proposals: Proposal[],
	projectId: string | null,
): ReviewOutcome {
	const outcome: ReviewOutcome = { added: [], updated: 0, rejected: 0 };
	for (const proposal of proposals) {
		const result = writeQuietly(() => {
			if (proposal.store === "project" && !projectId)
				return { ok: false, error: "missing project" };
			const scope: MemoryScope =
				proposal.store === "project" && projectId
					? { kind: "project", projectId }
					: { kind: "global" };
			const sameScope = (other: MemoryScope) =>
				other.kind === scope.kind &&
				(other.kind === "global" ||
					(scope.kind === "project" && other.projectId === scope.projectId));
			if (
				store
					.pending()
					.some(
						(pending) =>
							sameScope(pending.scope) &&
							((proposal.action !== "remove" &&
								pending.newText?.trim() === proposal.text.trim()) ||
								(proposal.action !== "add" &&
									pending.oldText === proposal.old)),
					)
			)
				return { ok: false, error: "legacy pending change" };
			if (proposal.action !== "remove") {
				const entries = [
					...store
						.entries({ kind: "global" })
						.filter(
							(entry) =>
								proposal.action !== "replace" ||
								scope.kind !== "global" ||
								entry !== proposal.old,
						),
					...(projectId
						? store
								.entries({ kind: "project", projectId })
								.filter(
									(entry) =>
										proposal.action !== "replace" ||
										scope.kind !== "project" ||
										entry !== proposal.old,
								)
						: []),
				];
				if (
					approvalReason(proposal.text) ||
					nearDuplicate(proposal.text, entries)
				)
					return { ok: false, error: "not safe for automatic update" };
			}
			if (proposal.action === "add") return store.add(scope, proposal.text);
			return store.updateExact(
				scope,
				proposal.old,
				proposal.action === "replace" ? proposal.text : undefined,
			);
		});
		if (!result.ok) outcome.rejected += 1;
		else if (proposal.action === "add") outcome.added.push(proposal.text);
		else outcome.updated += 1;
	}
	return outcome;
}

/**
 * The automatic memory review (D-89, D-90): every 10th user turn in a chat,
 * the chat's own agent CLI reads the chat with its small model, tools off, and
 * proposes memory changes.
 */
export function createMemoryReviewer(options: {
	db: HostDb;
	runtime: () => ChatRuntime;
	store?: MemoryStore;
	enabled?: () => boolean;
	run?: typeof runHeadlessAgent;
	/** Whether this agent's provider is at its quota limit. */
	atLimit?: (agent: string) => Promise<boolean>;
}) {
	const store = options.store ?? createMemoryStore();
	const run = options.run ?? runHeadlessAgent;
	const atLimit =
		options.atLimit ??
		((agent: string) =>
			defaultAccountAtLimit(
				options.db,
				resolveHostAgentConfig(options.db, agent)?.presetId ?? agent,
			));

	const enabled = options.enabled ?? (() => store.autoUpdatesEnabled());

	async function review(sessionId: string): Promise<number> {
		if (!enabled()) return 0;
		const runtime = options.runtime();
		const row = runtime.sessions.get(sessionId);
		if (!row) return 0;
		const agent = row.agentConfigId ?? presetForAnyHarness(row.harness);
		if (!agent) return 0;
		// A quota that cannot be read does not stop the review; the CLI then fails on its own.
		// shortcut: a cold quota read (up to ~10 s) holds the one review slot; check before taking the slot if reviews get skipped.
		if (await atLimit(agent).catch(() => false)) {
			appendFeatureEvent(
				process.env.ORGANON_HOME_DIR,
				"memory_review_skipped",
				{
					agent,
					reason: "at_limit",
				},
			);
			return 0;
		}
		if (!enabled()) return 0;
		const command = resolveNonInteractiveCommand(
			options.db,
			agent,
			suggestionSafeArgs,
		);
		if (!command) return 0;
		const projectId = projectIdForScope(options.db, row.scopeId);
		const output = await run(
			command,
			buildReviewPrompt({
				transcript: buildTranscript(
					transcriptLines(readEnvelopes(runtime, sessionId)),
				),
				globalEntries: store.entries({ kind: "global" }),
				projectEntries: projectId
					? store.entries({ kind: "project", projectId })
					: null,
				dismissed: store.dismissed(),
			}),
			{ label: "memoryReview", timeoutMs: REVIEW_TIMEOUT_MS },
		);
		if (output === null || !enabled()) return 0;
		const current = runtime.sessions.get(sessionId);
		if (!current || current.epoch !== row.epoch || current.closedAt) return 0;
		const outcome = applyProposals(store, parseProposals(output), projectId);
		appendFeatureEvent(process.env.ORGANON_HOME_DIR, "memory_reviewed", {
			agent,
			added: outcome.added.length,
			updated: outcome.updated,
			rejected: outcome.rejected,
		});
		return outcome.added.length + outcome.updated;
	}

	const counter = createTurnCounter(async (sessionId, turnId) => {
		const count = await review(sessionId);
		if (!count) return;
		const runtime = options.runtime();
		const now = Date.now();
		runtime.subscriptions.publish(
			runtime.journal.appendEnvelope(sessionId, {
				type: "item",
				turnId,
				item: {
					id: randomUUID(),
					kind: "notice",
					noticeKind: "info",
					startedAtMs: now,
					completedAtMs: now,
					memoryUpdates: count,
				},
			}),
		);
	});
	return Object.assign(counter, {
		/**
		 * Reviews a chat the Rust host runs, which counts its own turns and writes
		 * the notice itself. Returns how many entries changed.
		 */
		reviewNow: async (sessionId: string) =>
			(await counter.exclusive(() => review(sessionId))) ?? 0,
	});
}

export type MemoryReviewer = ReturnType<typeof createMemoryReviewer>;
