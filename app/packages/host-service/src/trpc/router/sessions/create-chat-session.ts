import { TRPCError } from "@trpc/server";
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

const failedBeforeStart = new WeakSet<object>();

/** Whether `error` failed a chat create before any agent started, so it may be started again. */
export function startedNoChat(error: unknown): boolean {
	return (
		typeof error === "object" && error !== null && failedBeforeStart.has(error)
	);
}

function noRustHost(): TRPCError {
	return new TRPCError({
		code: "PRECONDITION_FAILED",
		message: "Chats run in the Rust host, which this host is not behind.",
	});
}

function startedNothing(error: unknown): never {
	if (typeof error === "object" && error !== null) failedBeforeStart.add(error);
	throw error;
}

/** Starts a chat in the Rust host, which runs every chat. */
export async function createChatSession(
	rustChats: RustHostChats | undefined,
	target: ChatTarget,
	input: CreateChatSessionInput,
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
	if (!rustChats) startedNothing(noRustHost());
	// A lost answer from the Rust host may leave a chat running there; its refusal does not.
	const there = await rustChats
		.create({ ...start, workspaceId: input.workspaceId })
		.catch((error: unknown) => {
			if (error instanceof RustHostRefusal) startedNothing(error);
			throw error;
		});
	if (!there) startedNothing(noRustHost());
	const { sessionId } = there;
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
		await rustChats.prompt({
			commandId,
			sessionId,
			clientId: sessionsClientId(commandId),
			content,
		});
	return {
		kind: "chat",
		sessionId,
		terminalId: there.terminalId ?? sessionId,
		label: target.label,
	};
}
