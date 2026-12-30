import { isRustSession } from "@organon/chat/core";
import type { CreateSessionInput, PromptInput } from "@organon/chat/protocol";
import { z } from "zod";
import type { TerminalAgentStore } from "../terminal-agents/store";

export type ClosedMidTurnChat = {
	sessionId: string;
	workspaceId: string;
	title: string | null;
};

export interface FrontDoorConfig {
	/** Where the Rust host answers, in front of this one. */
	endpoint: string;
	secret: string;
}

/** What this process needs of the chats the Rust host runs. Goes when host-service retires (phase 20). */
export interface RustHostChats {
	/** Starts a chat there when the Rust host takes its agent; `null` leaves it to this host. */
	create(
		input: Omit<CreateSessionInput, "agentConfigId"> & {
			/** `null`: the default account, with no config inherited from another chat. */
			agentConfigId?: string | null;
		},
	): Promise<{ sessionId: string; terminalId: string | null } | null>;
	/** Prompts a chat that runs, attachments included. */
	prompt(input: PromptInput): Promise<void>;
	/** Starts the chat's agent again when it had stopped, which gives the chat a new ID. */
	send(
		message: {
			workspaceId: string;
			sessionId: string;
			prompt: string;
			commandId?: string;
		},
		signal?: AbortSignal,
	): Promise<{ sessionId: string }>;
	close(input: { sessionId: string; userClosed?: boolean }): Promise<void>;
	/** Open chats the last restart cut off mid-turn. */
	cutOff(): Promise<ClosedMidTurnChat[]>;
	resumeCutOff(): Promise<number>;
	keepCutOffPaused(): Promise<void>;
}

const cutOffSchema = z.array(
	z.object({
		sessionId: z.string(),
		workspaceId: z.string(),
		title: z.string().nullable(),
	}),
);
const createdSchema = z.object({
	sessionId: z.string(),
	terminalId: z.string().nullable(),
});
const sentSchema = z.object({
	result: z.object({
		data: z.object({ json: z.object({ sessionId: z.string() }) }),
	}),
});
const resumedSchema = z.object({ resumed: z.number() });
const messageSchema = z.object({ message: z.string() });
const refusalSchema = z.object({
	error: z.union([
		messageSchema,
		z.object({ json: messageSchema }).transform(({ json }) => json),
	]),
});

/** The Rust host answered the call with an error: it refused it. */
export class RustHostRefusal extends Error {}

export function createRustHostChats(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): RustHostChats {
	const call = async (
		path: string,
		body?: unknown,
		signal?: AbortSignal,
	): Promise<unknown> => {
		const response = await fetchImpl(`${endpoint}${path}`, {
			method: body === undefined ? "GET" : "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			...(body === undefined ? {} : { body: JSON.stringify(body) }),
			...(signal ? { signal } : {}),
		});
		const answer: unknown = await response.json().catch(() => null);
		if (response.ok) return answer;
		// The front door has no such route until it runs chats, and hands it on to this host.
		if (response.status === 404 && path.startsWith("/next/")) return null;
		const refusal = refusalSchema.safeParse(answer);
		throw new RustHostRefusal(
			refusal.success
				? refusal.data.error.message
				: `The Rust host answered ${response.status}`,
		);
	};
	return {
		create: async (input) => {
			const answer = await call("/next/chats/create", input);
			return answer === null ? null : createdSchema.parse(answer);
		},
		prompt: async (input) => {
			await call("/chat-v3/trpc/prompt", input);
		},
		send: async (message, signal) => {
			const answer = await call(
				"/trpc/sessions.send",
				{ json: message },
				signal,
			);
			return sentSchema.parse(answer).result.data.json;
		},
		close: async (input) => {
			await call("/chat-v3/trpc/closeSession", input);
		},
		cutOff: async () => {
			const answer = await call("/next/chats/cut-off");
			return answer === null ? [] : cutOffSchema.parse(answer);
		},
		resumeCutOff: async () => {
			const answer = await call("/next/chats/cut-off/resume", {});
			return answer === null ? 0 : resumedSchema.parse(answer).resumed;
		},
		keepCutOffPaused: async () => {
			await call("/next/chats/cut-off/keep-paused", {});
		},
	};
}

/** Stops the agents the Rust host runs in a workspace, before its folder goes. */
export async function closeRustChats(
	chats: Pick<RustHostChats, "close">,
	store: Pick<TerminalAgentStore, "listByWorkspace">,
	workspaceId: string,
): Promise<void> {
	const running = store
		.listByWorkspace(workspaceId)
		.flatMap(({ chatSessionId }) => chatSessionId ?? [])
		.filter(isRustSession);
	await Promise.all(running.map((sessionId) => chats.close({ sessionId })));
}
