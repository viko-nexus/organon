import { expect, test } from "bun:test";
import type { ChatRuntime } from "@organon/chat-runtime";
import {
	type RustHostChats,
	RustHostRefusal,
} from "../../../chat-agents/rustHostChats";
import { failedLaunch } from "../workspace-creation/shared/dispatch-agents";
import { createChatSession, startedNoChat } from "./create-chat-session";

const target = { harness: "claude-acp", label: "Claude", attachments: [] };
const input = { workspaceId: "ws-1", agent: "claude", prompt: "go" };

function chatThat(prompt: () => void): ChatRuntime {
	return {
		commands: {
			createSession: () => ({ sessionId: "node:1" }),
			prompt,
		},
		live: { get: () => undefined },
	} as unknown as ChatRuntime;
}

function rustThat(create: () => Promise<never>): RustHostChats {
	return { create } as unknown as RustHostChats;
}

async function failure(run: Promise<unknown>): Promise<unknown> {
	return run.then(
		() => {
			throw new Error("the create did not fail");
		},
		(error: unknown) => error,
	);
}

test("a create the Rust host refused started nothing", async () => {
	const error = await failure(
		createChatSession(
			chatThat(() => undefined),
			rustThat(async () => {
				throw new RustHostRefusal("This agent's chats cannot start");
			}),
			target,
			input,
			"/w",
		),
	);
	expect(startedNoChat(error)).toBe(true);
	expect(failedLaunch(error)).toEqual({
		ok: false,
		error: "This agent's chats cannot start",
		notStarted: true,
	});
});

test("a lost answer or a failed prompt may have left a chat running", async () => {
	const lost = await failure(
		createChatSession(
			chatThat(() => undefined),
			rustThat(async () => {
				throw new TypeError("fetch failed");
			}),
			target,
			input,
			"/w",
		),
	);
	const unprompted = await failure(
		createChatSession(
			chatThat(() => {
				throw new Error("no prompt");
			}),
			undefined,
			target,
			input,
			"/w",
		),
	);
	for (const error of [lost, unprompted]) {
		expect(startedNoChat(error)).toBe(false);
		expect(failedLaunch(error)).not.toHaveProperty("notStarted");
	}
});
