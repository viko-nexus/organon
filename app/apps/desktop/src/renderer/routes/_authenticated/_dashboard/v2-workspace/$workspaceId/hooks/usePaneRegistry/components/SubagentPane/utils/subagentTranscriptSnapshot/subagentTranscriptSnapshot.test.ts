import { describe, expect, test } from "bun:test";
import type { ToolCall } from "@organon/chat/protocol";
import {
	type SubagentTranscriptEntry,
	subagentTranscriptSnapshot,
} from "./subagentTranscriptSnapshot";

const items = (
	entries: SubagentTranscriptEntry[],
	running = false,
): Record<string, unknown>[] =>
	[
		...subagentTranscriptSnapshot(entries, {
			running,
			resultTitle: "Output",
		}).items.values(),
	].map(({ item }) => {
		const { id, kind } = item;
		if (item.kind === "tool_call") {
			const call = item as ToolCall;
			return {
				id,
				kind,
				title: call.title,
				status: call.status,
				output: call.content.map((c) =>
					c.type === "text" ? c.text.replace(/^```\n|\n```$/g, "") : "",
				),
			};
		}
		return { id, kind };
	});

describe("subagentTranscriptSnapshot", () => {
	test("a result joins the call with the same callId", () => {
		expect(
			items([
				{ id: "u", kind: "user", text: "look" },
				{
					id: "c",
					kind: "tool_call",
					toolName: "Read",
					text: "/a.ts",
					callId: "k1",
				},
				{ id: "a", kind: "assistant", text: "reading" },
				{ id: "r", kind: "tool_result", text: "done", callId: "k1" },
			]),
		).toEqual([
			{ id: "0:u", kind: "user_message" },
			{
				id: "1:c",
				kind: "tool_call",
				title: "/a.ts",
				status: "completed",
				output: ["done"],
			},
			{ id: "2:a", kind: "agent_message" },
		]);
	});

	test("without a shared callId a call and a result show unpaired", () => {
		expect(
			items([
				{ id: "c1", kind: "tool_call", toolName: "Bash", text: "ls" },
				{ id: "r1", kind: "tool_result", text: "a.ts" },
				{
					id: "c2",
					kind: "tool_call",
					toolName: "Bash",
					text: "pwd",
					callId: "k2",
				},
				{ id: "r2", kind: "tool_result", text: "/w", callId: "other" },
			]),
		).toEqual([
			{
				id: "0:c1",
				kind: "tool_call",
				title: "ls",
				status: "completed",
				output: [],
			},
			{
				id: "1:r1",
				kind: "tool_call",
				title: "Output",
				status: "completed",
				output: ["a.ts"],
			},
			{
				id: "2:c2",
				kind: "tool_call",
				title: "pwd",
				status: "completed",
				output: [],
			},
			{
				id: "3:r2",
				kind: "tool_call",
				title: "Output",
				status: "completed",
				output: ["/w"],
			},
		]);
	});

	test("while the subagent runs, a call with an id waits for its result", () => {
		expect(
			items(
				[
					{
						id: "c",
						kind: "tool_call",
						toolName: "Bash",
						text: "sleep",
						callId: "k",
					},
					{ id: "n", kind: "tool_call", toolName: "Bash", text: "ls" },
				],
				true,
			).map((item) => item.status),
		).toEqual(["running", "completed"]);
	});

	test("each prompt starts a turn, and the last runs while the subagent does", () => {
		const snapshot = subagentTranscriptSnapshot(
			[
				{ id: "u1", kind: "user", text: "one" },
				{ id: "a1", kind: "assistant", text: "1" },
				{ id: "u2", kind: "user", text: "two" },
			],
			{ running: true, resultTitle: "Output" },
		);
		expect(
			[...snapshot.turns.values()].map((turn) => [turn.id, turn.status]),
		).toEqual([
			["turn-1", "completed"],
			["turn-2", "running"],
		]);
	});
});

test("a second result with a used callId shows unpaired, not over the first", () => {
	const shown = items([
		{ id: "c", kind: "tool_call", toolName: "Bash", text: "ls", callId: "k" },
		{ id: "r1", kind: "tool_result", text: "first", callId: "k" },
		{ id: "r2", kind: "tool_result", text: "second", callId: "k" },
	]);
	expect(shown.map((item) => item.output)).toEqual([["first"], ["second"]]);
});

test("an error result fails its call, and its output keeps its line breaks", () => {
	const snapshot = subagentTranscriptSnapshot(
		[
			{
				id: "c",
				kind: "tool_call",
				toolName: "Bash",
				text: "bun test",
				callId: "k",
			},
			{
				id: "r",
				kind: "tool_result",
				text: "1 test failed\nexit code 1 ```",
				callId: "k",
				isError: true,
			},
		],
		{ running: false, resultTitle: "Output" },
	);
	const call = [...snapshot.items.values()][0]?.item as ToolCall;
	expect(call.status).toBe("failed");
	expect(call.content).toEqual([
		{ type: "text", text: "````\n1 test failed\nexit code 1 ```\n````" },
	]);
});

test.each([
	"",
	" \n ",
	"   \n  \n",
])("an empty or blank result gives its call no output to open (%j)", (text) => {
	const snapshot = subagentTranscriptSnapshot(
		[
			{
				id: "c",
				kind: "tool_call",
				toolName: "Bash",
				text: "true",
				callId: "k",
			},
			{ id: "r", kind: "tool_result", text, callId: "k" },
		],
		{ running: false, resultTitle: "Output" },
	);
	const call = [...snapshot.items.values()][0]?.item as ToolCall;
	expect(call.content).toEqual([]);
});
