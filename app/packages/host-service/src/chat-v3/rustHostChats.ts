import { z } from "zod";
import type { ClosedMidTurnChat } from "./closedMidTurn";

export interface FrontDoorConfig {
	/** Where the Rust host answers, in front of this one. */
	endpoint: string;
	secret: string;
}

/** What this process needs of the chats the Rust host runs. Goes when host-service retires (phase 20). */
export interface RustHostChats {
	/** Starts the chat's agent again when it had stopped. */
	send(
		message: {
			workspaceId: string;
			sessionId: string;
			terminalId?: string;
			prompt: string;
		},
		signal?: AbortSignal,
	): Promise<void>;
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
const resumedSchema = z.object({ resumed: z.number() });
const refusalSchema = z.object({
	error: z.object({ json: z.object({ message: z.string() }) }),
});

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
		// The front door has no such route until it runs chats, and hands it on to this host.
		if (response.status === 404) return null;
		if (response.ok) return answer;
		const refusal = refusalSchema.safeParse(answer);
		throw new Error(
			refusal.success
				? refusal.data.error.json.message
				: `The Rust host answered ${response.status}`,
		);
	};
	return {
		send: async (message, signal) => {
			await call("/trpc/sessions.send", { json: message }, signal);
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
