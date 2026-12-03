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

export async function closeChatForProviderSwitch({
	transport,
	sessionId,
	setAccount,
}: {
	transport: Pick<Transport, "closeSession">;
	sessionId: string | null;
	setAccount: () => Promise<unknown>;
}): Promise<void> {
	if (sessionId) await transport.closeSession({ sessionId });
	await setAccount();
}

export async function closeChatForAccountSwitch({
	transport,
	sessionId,
	setAccount,
	onClosed,
}: {
	transport: Transport;
	sessionId: string;
	setAccount: () => Promise<unknown>;
	onClosed?: (queued: UserContent[][]) => void;
}): Promise<UserContent[][]> {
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
		setAccount: async () => {
			onClosed?.(queued);
			await setAccount();
		},
	});
	return queued;
}
