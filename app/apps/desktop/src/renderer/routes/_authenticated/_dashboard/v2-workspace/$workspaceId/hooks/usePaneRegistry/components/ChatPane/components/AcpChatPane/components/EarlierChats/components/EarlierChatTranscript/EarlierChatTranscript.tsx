import type { EarlierChat } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { useSessionClient } from "../../../../../../../ChatSession/hooks/useSessionClient";
import { EarlierChatMessages } from "./components/EarlierChatMessages";

/** One earlier chat of the pane, read-only: what the user and agent said. */
export function EarlierChatTranscript({ chat }: { chat: EarlierChat }) {
	const { client } = useSessionClient(chat.sessionId);
	if (!client) return null;
	return <EarlierChatMessages chat={chat} client={client} />;
}
