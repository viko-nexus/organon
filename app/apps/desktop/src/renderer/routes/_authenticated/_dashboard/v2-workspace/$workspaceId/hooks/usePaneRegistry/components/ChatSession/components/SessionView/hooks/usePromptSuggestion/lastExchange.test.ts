import { expect, test } from "bun:test";
import type { SessionSnapshot } from "@organon/chat/core";
import { lastExchange } from "./lastExchange";

type Items = SessionSnapshot["items"];
const items = (list: Record<string, unknown>[]): Items =>
	new Map(
		list.map((item) => [
			item.id as string,
			{ item: item as never, turnId: "t" },
		]),
	);
const user = (id: string, text: string, extra = {}) => ({
	id,
	kind: "user_message",
	content: [{ type: "text", text }],
	...extra,
});
const agent = (id: string, text: string, extra = {}) => ({
	id,
	kind: "agent_message",
	text,
	...extra,
});

test("is the last user message and the agent's last reply after it", () => {
	expect(
		lastExchange(
			items([
				user("u1", "first"),
				agent("a1", "old"),
				user("u2", "rename the file"),
				agent("a2", "Renamed."),
				agent("a3", "Shall I update the date too?"),
			]),
		),
	).toMatchObject({
		key: "a3",
		turnId: "t",
		userMessage: "rename the file",
		agentMessage: "Shall I update the date too?",
	});
});

test("skips subagent replies and messages from a parent agent", () => {
	expect(
		lastExchange(
			items([
				user("u1", "go"),
				agent("a1", "Done."),
				agent("s1", "subagent note", { parentItemId: "tool-1" }),
				user("p1", "from parent", { from: "parent" }),
			]),
		)?.key,
	).toBe("a1");
});

test("is null before the agent has replied to the last message", () => {
	expect(lastExchange(items([user("u1", "go")]))).toBeNull();
	expect(
		lastExchange(
			items([user("u1", "go"), agent("a1", "ok"), user("u2", "next")]),
		),
	).toBeNull();
});
