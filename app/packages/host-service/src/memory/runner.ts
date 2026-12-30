import { eq } from "drizzle-orm";
import type { HostDb } from "../db";
import { workspaces } from "../db/schema";
import { approvalReason, nearDuplicate, type Proposal } from "./review";
import type { MemoryScope, MemoryStore, WriteResult } from "./store";

export function projectIdForScope(db: HostDb, scopeId: string): string | null {
	return (
		db
			.select({ projectId: workspaces.projectId })
			.from(workspaces)
			.where(eq(workspaces.id, scopeId))
			.get()?.projectId ?? null
	);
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
