import { describe, expect, test } from "bun:test";
import type { SessionSnapshot, StoredItem } from "@organon/chat/core";
import type { Turn } from "@organon/chat/protocol";
import { newChatHandoff } from "./newChatHandoff";

function snapshot(
	items: [string, StoredItem][],
	turns: [string, Turn["status"]][],
): Pick<SessionSnapshot, "items" | "turns"> {
	return {
		items: new Map(items),
		turns: new Map(
			turns.map(([id, status]) => [id, { id, status, startedAtMs: 0 }]),
		),
	};
}

const request: [string, StoredItem] = [
	"u1",
	{
		turnId: "t2",
		item: {
			id: "u1",
			kind: "user_message",
			startedAtMs: 10,
			clientId: "c1",
			content: [{ type: "text", text: "write the handoff" }],
		},
	},
];

function reply(id: string, text: string, at: number, parent?: string) {
	return [
		id,
		{
			turnId: "t2",
			item: {
				id,
				kind: "agent_message",
				startedAtMs: at,
				text,
				...(parent ? { parentItemId: parent } : {}),
			},
		},
	] as [string, StoredItem];
}

describe("newChatHandoff", () => {
	test("waits until the request has a turn that finished", () => {
		expect(newChatHandoff(snapshot([], []), "c1")).toEqual({
			state: "waiting",
		});
		expect(
			newChatHandoff(snapshot([request], [["t2", "running"]]), "c1"),
		).toEqual({ state: "waiting" });
	});

	test("takes the last top-level reply of that turn", () => {
		const done = snapshot(
			[
				request,
				reply("a1", "Let me write it.", 11),
				reply("s1", "subagent note", 12, "tool-1"),
				reply("a2", "## Goal\\nShip it", 13),
			],
			[["t2", "completed"]],
		);
		expect(newChatHandoff(done, "c1")).toEqual({
			state: "ready",
			text: "## Goal\\nShip it",
		});
	});

	test("fails when the turn did not complete or wrote nothing", () => {
		expect(
			newChatHandoff(snapshot([request], [["t2", "interrupted"]]), "c1"),
		).toEqual({ state: "failed" });
		expect(
			newChatHandoff(snapshot([request], [["t2", "completed"]]), "c1"),
		).toEqual({ state: "failed" });
	});
});
