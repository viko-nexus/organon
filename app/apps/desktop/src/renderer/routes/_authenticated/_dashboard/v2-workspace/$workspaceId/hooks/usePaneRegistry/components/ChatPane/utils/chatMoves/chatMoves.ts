import type { ChatMove, ChatPaneData } from "../../../../../../types";

const KEPT_MOVES = 20;

/** The pane's moves, oldest first; a pane saved by an older build has only its last one. */
export function paneMoves(
	data: Pick<ChatPaneData, "moves" | "lastMove">,
): ChatMove[] {
	return data.moves ?? (data.lastMove ? [data.lastMove] : []);
}

/** Adds a move with its time, keeping the newest 20. */
export function withMove(
	moves: readonly ChatMove[],
	move: ChatMove,
	now: number,
): ChatMove[] {
	return [...moves, { ...move, at: now }].slice(-KEPT_MOVES);
}
