import { expect, test } from "bun:test";
import { paneMoves, withMove } from "./chatMoves";

test("an older pane's last move reads as its only move", () => {
	const move = { to: "Codex", from: "Claude" };
	expect(paneMoves({ lastMove: move })).toEqual([move]);
	expect(paneMoves({ lastMove: move, moves: [] })).toEqual([]);
	expect(paneMoves({})).toEqual([]);
});

test("moves keep their time and only the newest 20 stay", () => {
	let moves = paneMoves({});
	for (let i = 0; i < 25; i++)
		moves = withMove(moves, { to: `p${i}`, from: "x" }, i);
	expect(moves).toHaveLength(20);
	expect(moves[0]).toEqual({ to: "p5", from: "x", at: 5 });
	expect(moves.at(-1)?.at).toBe(24);
});
