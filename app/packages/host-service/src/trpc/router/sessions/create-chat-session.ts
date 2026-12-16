import type { PromptInput } from "@organon/chat/protocol";
import { type ChatRuntime, isRustSession } from "@organon/chat-runtime";
import type { RustHostChats } from "../../../chat-v3/rustHostChats";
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
export async function promptChat(
	chat: ChatRuntime,
	rustChats: RustHostChats | undefined,
	input: PromptInput,
): Promise<void> {
	if (rustChats && isRustSession(input.sessionId))
		return rustChats.prompt(input);
	chat.commands.prompt(input);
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
	const there = await rustChats?.create({
		...start,
		workspaceId: input.workspaceId,
	});
	const { sessionId } =
		there ??
		chat.commands.createSession({
			...start,
			scopeId: input.workspaceId,
			cwd,
		});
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
