import { describe, expect, test } from "bun:test";
import type { SessionSnapshot, StoredItem } from "@organon/chat/core";
import type { Turn } from "@organon/chat/protocol";
import {
	forgetNewChatHandoff,
	newChatHandoff,
	pendingNewChatHandoff,
	rememberNewChatHandoff,
} from "./newChatHandoff";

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
			started: false,
		});
		expect(
			newChatHandoff(snapshot([request], [["t2", "running"]]), "c1"),
		).toEqual({ state: "waiting", started: true });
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

	test("fails when the request could not be sent", () => {
		expect(
			newChatHandoff(snapshot([], []), "c1", [
				{
					commandId: "x",
					clientId: "c1",
					content: [],
					state: "failed",
					attempts: 3,
					lastError: "offline",
				},
			]),
		).toEqual({ state: "failed" });
	});
});

describe("pending new-chat handoffs", () => {
	test("survive a remount of the chat view, per session", () => {
		rememberNewChatHandoff("s1", "c1");
		expect(pendingNewChatHandoff("s1")).toBe("c1");
		expect(pendingNewChatHandoff("s2")).toBeNull();
		forgetNewChatHandoff("s1");
		expect(pendingNewChatHandoff("s1")).toBeNull();
	});
});
