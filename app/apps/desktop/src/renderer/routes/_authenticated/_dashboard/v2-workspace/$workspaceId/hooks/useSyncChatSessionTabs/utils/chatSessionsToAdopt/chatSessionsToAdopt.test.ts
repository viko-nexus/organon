import { afterEach, describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { PaneViewerData } from "../../../../types";
import {
	ignoreChatTerminal,
	markChatSessionClosed,
} from "../../../../utils/closedChatSessions";
import {
	addPendingChatStop,
	removePendingChatStop,
} from "../../../../utils/pendingChatStops";
import { chatSessionsToAdopt } from "./chatSessionsToAdopt";

const NOW = 1_000_000;
const WORKSPACE_ID = "workspace-1";

const listed = (sessionId: string, overrides = {}) => ({
	sessionId,
	harness: "claude-acp",
	harnessSessionId: `native-${sessionId}`,
	title: `Chat ${sessionId}`,
	updatedAt: NOW - 1000,
	live: true,
	terminalId: `terminal-${sessionId}`,
	...overrides,
});

const adoptedIds = (
	sessions: ReturnType<typeof listed>[],
	tabs = createWorkspaceStore<PaneViewerData>().getState().tabs,
) =>
	chatSessionsToAdopt({
		sessions,
		tabs,
		workspaceId: WORKSPACE_ID,
	}).map((target) => target.sessionId);

const cleanups: Array<() => void> = [];
afterEach(() => {
	for (const cleanup of cleanups.splice(0)) cleanup();
});

describe("chatSessionsToAdopt", () => {
	it("adopts live chats no pane shows, oldest first", () => {
		expect(
			chatSessionsToAdopt({
				sessions: [
					listed("new", { updatedAt: NOW - 1 }),
					listed("old", { updatedAt: NOW - 2, agentProfileId: "deployer" }),
				],
				tabs: [],
				workspaceId: WORKSPACE_ID,
			}),
		).toEqual([
			{
				sessionId: "old",
				presetId: "claude",
				harnessSessionId: "native-old",
				agentProfileId: "deployer",
				terminalId: "terminal-old",
				title: "Chat old",
			},
			{
				sessionId: "new",
				presetId: "claude",
				harnessSessionId: "native-new",
				terminalId: "terminal-new",
				title: "Chat new",
			},
		]);
	});

	it("adopts a chat started without a terminal under its session id", () => {
		const [target] = chatSessionsToAdopt({
			sessions: [listed("mobile", { terminalId: null })],
			tabs: [],
			workspaceId: WORKSPACE_ID,
		});
		expect(target?.terminalId).toBe("mobile");
	});

	it("skips unsupported, closed, and already shown chats", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			panes: [
				{
					kind: "chat-v3",
					data: {
						terminalId: "pane-terminal",
						sessionId: "shown",
						agent: { id: "claude" },
					},
				},
			],
		});
		store.getState().addTab({
			panes: [
				{
					kind: "chat-v3",
					data: {
						terminalId: "terminal-creating",
						sessionId: null,
						agent: { id: "claude" },
					},
				},
			],
		});
		cleanups.push(markChatSessionClosed("closed"));
		expect(
			adoptedIds(
				[
					listed("closed-by-host", { live: false, closedAt: NOW }),
					listed("closed-by-user", { live: false, closedByUser: true }),
					listed("unknown", { harness: "unknown" }),
					listed("closed"),
					listed("shown"),
					listed("creating"),
				],
				store.getState().tabs,
			),
		).toEqual([]);
	});

	it("adopts every open chat, running or finished", () => {
		const sessions = Array.from({ length: 12 }, (_, index) =>
			listed(`chat-${index}`, {
				updatedAt: index,
				live: index % 2 === 0,
				terminalId: index % 2 === 0 ? `terminal-chat-${index}` : null,
			}),
		);
		expect(adoptedIds(sessions)).toEqual(
			sessions.map((session) => session.sessionId),
		);
	});

	it("adopts a finished chat under its session id", () => {
		const [target] = chatSessionsToAdopt({
			sessions: [listed("finished", { live: false, terminalId: null })],
			tabs: [],
			workspaceId: WORKSPACE_ID,
		});
		expect(target?.terminalId).toBe("finished");
	});

	it("skips chats on an ignored terminal, such as a closed tab's or a fork loader's", () => {
		cleanups.push(ignoreChatTerminal("terminal-stray"));
		expect(adoptedIds([listed("stray"), listed("other")])).toEqual(["other"]);
	});

	it("skips chats another window is stopping, by session or terminal", () => {
		addPendingChatStop(WORKSPACE_ID, "stopping");
		addPendingChatStop(WORKSPACE_ID, "replaced", "terminal-leaked");
		addPendingChatStop("other-workspace", "elsewhere");
		cleanups.push(
			() => removePendingChatStop("stopping"),
			() => removePendingChatStop("replaced"),
			() => removePendingChatStop("elsewhere"),
		);
		expect(
			adoptedIds([listed("stopping"), listed("leaked"), listed("elsewhere")]),
		).toEqual(["elsewhere"]);
	});

	it("opens no second tab for a conversation a pane already shows", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			panes: [
				{
					kind: "chat-v3",
					data: {
						terminalId: "terminal-main",
						sessionId: "current",
						agent: { id: "claude", sessionId: "native-conversation" },
					},
				},
			],
		});
		expect(
			adoptedIds(
				[
					listed("resumed", {
						harnessSessionId: "native-conversation",
						live: false,
					}),
				],
				store.getState().tabs,
			),
		).toEqual([]);
	});

	it("adopts one tab per conversation, its newest session", () => {
		expect(
			adoptedIds([
				listed("older", {
					harnessSessionId: "native-shared",
					updatedAt: NOW - 2,
				}),
				listed("newer", {
					harnessSessionId: "native-shared",
					updatedAt: NOW - 1,
				}),
			]),
		).toEqual(["newer"]);
	});

	it("still opens a live run of a conversation a stopped pane shows", () => {
		const store = createWorkspaceStore<PaneViewerData>();
		store.getState().addTab({
			panes: [
				{
					kind: "chat-v3",
					data: {
						terminalId: "terminal-main",
						sessionId: "stopped",
						agent: { id: "claude", sessionId: "native-conversation" },
					},
				},
			],
		});
		expect(
			adoptedIds(
				[
					listed("stopped", {
						harnessSessionId: "native-conversation",
						live: false,
					}),
					listed("running", { harnessSessionId: "native-conversation" }),
				],
				store.getState().tabs,
			),
		).toEqual(["running"]);
	});
});
