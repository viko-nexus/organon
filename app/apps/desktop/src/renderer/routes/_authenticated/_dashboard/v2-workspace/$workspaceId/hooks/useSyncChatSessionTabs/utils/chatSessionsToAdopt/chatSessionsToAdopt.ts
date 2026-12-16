import { presetForAcpHarness } from "@organon/chat/core";
import type { Tab } from "@organon/panes";
import type { ChatPaneData, PaneViewerData } from "../../../../types";
import {
	isChatSessionClosed,
	isChatTerminalIgnored,
} from "../../../../utils/closedChatSessions";
import type { ChatSessionTarget } from "../../../../utils/focusChatSession";
import {
	readPendingChatStops,
	readPendingChatStopTerminalIds,
} from "../../../../utils/pendingChatStops";
import { chatConversationKey } from "../../../../utils/sameChat";

export interface ListedChatSession {
	sessionId: string;
	harness: string;
	harnessSessionId: string | null;
	agentConfigId?: string | null;
	agentProfileId?: string | null;
	title: string | null;
	updatedAt: number;
	live: boolean;
	terminalId: string | null;
	closedByUser?: boolean;
	closedAt?: number | null;
}

/**
 * Every open chat in the workspace that no pane shows, oldest first. A chat is
 * open until a person or the host closes it, whether or not its agent is still
 * running. A pane claims a chat by its session id or by its terminal id, so a
 * chat the desktop is still creating (or a pending cloud launch) is never
 * adopted twice. A chat with no terminal uses its session id, as the host's
 * `panes.newTab` does. A pane also claims its agent conversation: resuming
 * it makes a new session, which must not open a second tab of the same chat.
 */
export function chatSessionsToAdopt({
	sessions,
	tabs,
	workspaceId,
}: {
	sessions: readonly ListedChatSession[];
	tabs: readonly Tab<PaneViewerData>[];
	workspaceId: string;
}): ChatSessionTarget[] {
	const claimedSessionIds = new Set<string>(readPendingChatStops(workspaceId));
	const claimedTerminalIds = new Set<string>(
		readPendingChatStopTerminalIds(workspaceId),
	);
	// Conversation key -> session ids of the panes that show it.
	const claimedConversations = new Map<string, string[]>();
	for (const tab of tabs) {
		for (const pane of Object.values(tab.panes)) {
			const data = pane.data as Partial<ChatPaneData>;
			if (typeof data.terminalId === "string")
				claimedTerminalIds.add(data.terminalId);
			if (pane.kind === "chat-v3" && data.sessionId)
				claimedSessionIds.add(data.sessionId);
			const conversation =
				pane.kind === "chat-v3"
					? chatConversationKey(data.agent?.id, data.agent?.sessionId)
					: null;
			if (conversation)
				claimedConversations.set(conversation, [
					...(claimedConversations.get(conversation) ?? []),
					...(data.sessionId ? [data.sessionId] : []),
				]);
		}
	}
	const liveSessionIds = new Set(
		sessions
			.filter((session) => session.live)
			.map((session) => session.sessionId),
	);
	const targets: Array<ChatSessionTarget & { updatedAt: number; key: string }> =
		[];
	for (const session of sessions) {
		const terminalId = session.terminalId ?? session.sessionId;
		const open =
			session.live || (!session.closedAt && session.closedByUser !== true);
		if (!open) continue;
		if (isChatSessionClosed(session.sessionId)) continue;
		if (isChatTerminalIgnored(terminalId)) continue;
		if (claimedSessionIds.has(session.sessionId)) continue;
		if (claimedTerminalIds.has(terminalId)) continue;
		const presetId = presetForAcpHarness(session.harness);
		if (!presetId) continue;
		const conversation = chatConversationKey(
			presetId,
			session.harnessSessionId,
		);
		const claimedBy = conversation
			? claimedConversations.get(conversation)
			: undefined;
		// A live run of a shown conversation still opens, unless a pane shows it live.
		if (
			claimedBy &&
			(!session.live || claimedBy.some((id) => liveSessionIds.has(id)))
		)
			continue;
		targets.push({
			key: conversation ?? session.sessionId,
			sessionId: session.sessionId,
			presetId,
			terminalId,
			updatedAt: session.updatedAt,
			...(session.harnessSessionId
				? { harnessSessionId: session.harnessSessionId }
				: {}),
			...(session.agentConfigId
				? { agentConfigId: session.agentConfigId }
				: {}),
			...(session.agentProfileId
				? { agentProfileId: session.agentProfileId }
				: {}),
			...(session.title ? { title: session.title } : {}),
		});
	}
	// One tab per conversation: the newest of its sessions.
	const newest = new Map<string, (typeof targets)[number]>();
	for (const target of targets.sort((a, b) => a.updatedAt - b.updatedAt)) {
		newest.set(target.key, target);
	}
	return [...newest.values()]
		.sort((a, b) => a.updatedAt - b.updatedAt)
		.map(({ updatedAt: _updatedAt, key: _key, ...target }) => target);
}
