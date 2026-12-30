import { expect, mock, test } from "bun:test";
import {
	type RustHostChats,
	RustHostRefusal,
} from "../../../chat-agents/rustHostChats";
import { failedLaunch } from "../workspace-creation/shared/dispatch-agents";
import { createChatSession, startedNoChat } from "./create-chat-session";

const target = { harness: "claude-acp", label: "Claude", attachments: [] };
const input = { workspaceId: "ws-1", agent: "claude", prompt: "go" };
const sessionId = "rust:00000001-1234-4234-8234-123456789abc";

function rustThat(
	create: RustHostChats["create"],
	prompt: RustHostChats["prompt"] = async () => undefined,
): RustHostChats {
	return { create, prompt } as unknown as RustHostChats;
}

async function failure(run: Promise<unknown>): Promise<unknown> {
	return run.then(
		() => {
			throw new Error("the create did not fail");
		},
		(error: unknown) => error,
	);
}

test("starts the chat in the Rust host and prompts it there", async () => {
	const create = mock(async () => ({ sessionId, terminalId: "t-1" }));
	const prompt = mock(async (_input: unknown) => undefined);
	const created = await createChatSession(
		rustThat(create, prompt),
		target,
		{ ...input, commandId: "00000000-0000-4000-8000-000000000001" },
		"t-1",
	);
	expect(created).toEqual({
		kind: "chat",
		sessionId,
		terminalId: "t-1",
		label: "Claude",
	});
	expect(create.mock.calls[0]).toEqual([
		{
			commandId: "00000000-0000-4000-8000-000000000001",
			harness: "claude-acp",
			terminalId: "t-1",
			workspaceId: "ws-1",
		},
	] as never);
	expect(prompt.mock.calls[0]?.[0]).toMatchObject({
		sessionId,
		content: [{ type: "text", text: "go" }],
	});
});

test("a create the Rust host refused started nothing", async () => {
	const error = await failure(
		createChatSession(
			rustThat(async () => {
				throw new RustHostRefusal("This agent's chats cannot start");
			}),
			target,
			input,
		),
	);
	expect(startedNoChat(error)).toBe(true);
	expect(failedLaunch(error)).toEqual({
		ok: false,
		error: "This agent's chats cannot start",
		notStarted: true,
	});
});

test("with no Rust host to run it, no chat starts", async () => {
	for (const rustChats of [undefined, rustThat(async () => null)]) {
		const error = await failure(createChatSession(rustChats, target, input));
		expect(startedNoChat(error)).toBe(true);
		expect(error).toMatchObject({ code: "PRECONDITION_FAILED" });
	}
});

test("a lost answer or a failed prompt may have left a chat running", async () => {
	const lost = await failure(
		createChatSession(
			rustThat(async () => {
				throw new TypeError("fetch failed");
			}),
			target,
			input,
		),
	);
	const unprompted = await failure(
		createChatSession(
			rustThat(
				async () => ({ sessionId, terminalId: null }),
				async () => {
					throw new Error("no prompt");
				},
			),
			target,
			input,
		),
	);
	for (const error of [lost, unprompted]) {
		expect(startedNoChat(error)).toBe(false);
		expect(failedLaunch(error)).not.toHaveProperty("notStarted");
	}
});
