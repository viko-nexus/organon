import { isRustSession } from "@organon/chat/core";
import type { PromptInput } from "@organon/chat/protocol";
import type { ChatRuntime } from "@organon/chat-runtime";
import {
	type RustHostChats,
	RustHostRefusal,
} from "../../../chat-agents/rustHostChats";
import type { ChatLaunchAttachment } from "../agents/agents";
import type {
	ChatSessionResult,
	CreateChatSessionInput,
} from "./session-service";
import { sessionsClientId } from "./utils/sessionsClientId";

type ChatTarget = {
	harness: string;
	label: string;
	/** `null`: the default account, with no config inherited from another chat. */
	agentConfigId?: string | null;
	attachments: ChatLaunchAttachment[];
};

/** Prompts a chat in the host that runs it. */
async function promptChat(
	chat: ChatRuntime,
	rustChats: RustHostChats | undefined,
	input: PromptInput,
): Promise<void> {
	if (rustChats && isRustSession(input.sessionId))
		return rustChats.prompt(input);
	chat.commands.prompt(input);
}

const failedBeforeStart = new WeakSet<object>();

/** Whether `error` failed a chat create before any agent started, so it may be started again. */
export function startedNoChat(error: unknown): boolean {
	return (
		typeof error === "object" && error !== null && failedBeforeStart.has(error)
	);
}

function startedNothing(error: unknown): never {
	if (typeof error === "object" && error !== null) failedBeforeStart.add(error);
	throw error;
}

/** Starts a chat in the Rust host when that runs its agent, else in this one. */
export async function createChatSession(
	chat: ChatRuntime,
	rustChats: RustHostChats | undefined,
	target: ChatTarget,
	input: CreateChatSessionInput,
	cwd: string,
	terminalId: string = crypto.randomUUID(),
): Promise<ChatSessionResult> {
	const commandId = input.commandId ?? crypto.randomUUID();
	const start = {
		commandId,
		harness: target.harness,
		...(target.agentConfigId !== undefined
			? { agentConfigId: target.agentConfigId }
			: {}),
		terminalId,
		...(input.model ? { modelId: input.model } : {}),
		...(input.effort ? { effortId: input.effort } : {}),
		...(input.mode ? { modeId: input.mode } : {}),
		...(input.resumeSessionId
			? { resume: { harnessSessionId: input.resumeSessionId } }
			: {}),
	};
	// A lost answer from the Rust host may leave a chat running there; its refusal does not.
	const there = await rustChats
		?.create({ ...start, workspaceId: input.workspaceId })
		.catch((error: unknown) => {
			if (error instanceof RustHostRefusal) startedNothing(error);
			throw error;
		});
	let sessionId: string;
	try {
		({ sessionId } =
			there ??
			chat.commands.createSession({
				...start,
				scopeId: input.workspaceId,
				cwd,
			}));
	} catch (error) {
		startedNothing(error);
	}
	const content = [
		...(input.prompt?.trim()
			? [{ type: "text" as const, text: input.prompt }]
			: []),
		...target.attachments.map((attachment) => ({
			type: "attachment" as const,
			...attachment,
		})),
	];
	if (content.length)
		await promptChat(chat, rustChats, {
			commandId,
			sessionId,
			clientId: sessionsClientId(commandId),
			content,
		});
	return {
		kind: "chat",
		sessionId,
		terminalId:
			there?.terminalId ?? chat.live.get(sessionId)?.terminalId ?? sessionId,
		label: target.label,
	};
}
