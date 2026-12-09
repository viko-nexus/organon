import { presetForAnyHarness } from "@organon/chat/core";
import type { DurableEnvelope } from "@organon/chat/protocol";
import type { ChatRuntime } from "@organon/chat-runtime";
import type { DesktopNotification } from "@organon/shared/desktop-notification";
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
	pending: number;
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

/** Applies proposals: additions are saved at once, changes and removals wait. */
export function applyProposals(
	store: MemoryStore,
	proposals: Proposal[],
	projectId: string | null,
	sessionId: string,
): ReviewOutcome {
	const outcome: ReviewOutcome = { added: [], pending: 0, rejected: 0 };
	for (const proposal of proposals) {
		if (proposal.store === "project" && !projectId) {
			outcome.rejected += 1;
			continue;
		}
		const scope: MemoryScope =
			proposal.store === "project" && projectId
				? { kind: "project", projectId }
				: { kind: "global" };
		const similar =
			proposal.action === "add"
				? nearDuplicate(proposal.text, [
						...store.entries({ kind: "global" }),
						...(projectId ? store.entries({ kind: "project", projectId }) : []),
					])
				: null;
		const heldFor =
			proposal.action === "add"
				? similar
					? `Close to a saved entry: ${similar.slice(0, 200)}`
					: approvalReason(proposal.text)
				: null;
		const savesNow = proposal.action === "add" && heldFor === null;
		const result = writeQuietly(() =>
			proposal.action === "add"
				? savesNow
					? store.add(scope, proposal.text)
					: store.propose({
							scope,
							action: "add",
							oldText: "",
							newText: proposal.text,
							reason: heldFor ?? undefined,
							sessionId,
						})
				: store.propose({
						scope,
						action: proposal.action,
						oldText: proposal.old,
						newText: proposal.action === "replace" ? proposal.text : undefined,
						reason: proposal.reason,
						sessionId,
					}),
		);
		if (!result.ok) outcome.rejected += 1;
		else if (savesNow) outcome.added.push(proposal.text);
		else outcome.pending += 1;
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
	notify: (notification: DesktopNotification) => Promise<unknown>;
	store?: MemoryStore;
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

	async function review(sessionId: string): Promise<void> {
		const runtime = options.runtime();
		const row = runtime.sessions.get(sessionId);
		if (!row) return;
		const agent = row.agentConfigId ?? presetForAnyHarness(row.harness);
		if (!agent) return;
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
			return;
		}
		const command = resolveNonInteractiveCommand(
			options.db,
			agent,
			suggestionSafeArgs,
		);
		if (!command) return;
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
		if (output === null) return;
		const outcome = applyProposals(
			store,
			parseProposals(output),
			projectId,
			sessionId,
		);
		appendFeatureEvent(process.env.ORGANON_HOME_DIR, "memory_reviewed", {
			agent,
			added: outcome.added.length,
			pending: outcome.pending,
			rejected: outcome.rejected,
		});
		const lines = [
			...outcome.added.map((text) => `Saved: ${text}`),
			...(outcome.pending > 0
				? [
						`${outcome.pending} change(s) wait for your approval in Settings › Memory.`,
					]
				: []),
		];
		if (lines.length === 0) return;
		await options
			.notify({
				title:
					outcome.pending > 0 ? "Memory needs your approval" : "Memory updated",
				body: lines.join("\n").slice(0, 2_000),
				sound: false,
			})
			.catch(() => undefined);
	}

	return createTurnCounter(review);
}
