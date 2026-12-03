import type { ChatTransport } from "@organon/chat/client";
import type { UserContent } from "@organon/chat/protocol";

type Transport = Pick<ChatTransport, "getQueue"> & {
	respondToUsageLimit(
		input: Parameters<ChatTransport["respondToUsageLimit"]>[0],
	): Promise<unknown>;
	closeSession(
		input: Parameters<ChatTransport["closeSession"]>[0],
	): Promise<unknown>;
};

export type ClosedSwitch = {
	current: { sessionId: string; queued: UserContent[][] } | null;
};

export async function closeChatForProviderSwitch({
	transport,
	sessionId,
	setAccount,
	queued,
	onClosed,
	closed,
}: {
	transport: Pick<Transport, "closeSession"> &
		Partial<Pick<Transport, "getQueue">>;
	sessionId: string | null;
	setAccount: () => Promise<unknown>;
	queued?: UserContent[][];
	onClosed?: (queued: UserContent[][]) => void;
	closed?: ClosedSwitch;
}): Promise<UserContent[][]> {
	let saved =
		closed?.current?.sessionId === sessionId
			? closed.current.queued
			: undefined;
	if (!saved) {
		const snapshot =
			sessionId && transport.getQueue
				? await transport.getQueue({ sessionId })
				: null;
		saved =
			snapshot?.prompts.map((prompt) => prompt.fullContent ?? prompt.content) ??
			queued ??
			[];
		if (sessionId) {
			await transport.closeSession({ sessionId });
			if (closed) closed.current = { sessionId, queued: saved };
		}
		onClosed?.(saved);
	}
	await setAccount();
	return saved;
}

export async function closeChatForAccountSwitch({
	transport,
	sessionId,
	setAccount,
	onClosed,
	closed,
}: {
	transport: Transport;
	sessionId: string;
	setAccount: () => Promise<unknown>;
	onClosed?: (queued: UserContent[][]) => void;
	closed?: ClosedSwitch;
}): Promise<UserContent[][]> {
	if (closed?.current?.sessionId === sessionId) {
		await setAccount();
		return closed.current.queued;
	}
	await transport.respondToUsageLimit({
		sessionId,
		commandId: crypto.randomUUID(),
		action: "cancel_resume_at_reset",
	});
	const { prompts } = await transport.getQueue({ sessionId });
	// Older hosts send no fullContent, only the visible parts.
	const queued = prompts.map((prompt) => prompt.fullContent ?? prompt.content);
	await closeChatForProviderSwitch({
		transport,
		sessionId,
		queued,
		closed,
		setAccount: async () => {
			onClosed?.(queued);
			await setAccount();
		},
	});
	return queued;
}
