import { describe, expect, it } from "bun:test";
import { createWorkspaceStore } from "@organon/panes";
import type { ChatPaneData, PaneViewerData } from "../../types";
import {
	isChatSessionClosed,
	markChatSessionClosed,
} from "../closedChatSessions";
import { addPendingChatStop, readPendingChatStops } from "../pendingChatStops";
import { addChatTab, focusChatSession } from "./focusChatSession";

const session = {
	sessionId: "chat-1",
	presetId: "claude",
	harnessSessionId: "native-1",
	title: "Automation run",
};
const newStore = () => createWorkspaceStore<PaneViewerData>();

describe("focusChatSession", () => {
	it("opens an exact runtime session with its native id, title, and a fresh terminal id", () => {
		const store = newStore();
		markChatSessionClosed(session.sessionId);
		expect(focusChatSession({ store, session })).toBe("added");
		const tab = store.getState().tabs[0];
		if (!tab) throw new Error("Expected a chat tab");
		const data = Object.values(tab.panes)[0]?.data as ChatPaneData;
		expect(data).toMatchObject({
			sessionId: "chat-1",
			agent: { id: "claude", sessionId: "native-1" },
			chatTitle: "Automation run",
		});
		expect(data.terminalId).toBeTruthy();
		expect(data.terminalId).not.toBe(session.sessionId);
		expect(isChatSessionClosed(session.sessionId)).toBe(false);
	});

	it("reopens a chat on its agent config, such as 9Router, and as its agent", () => {
		const store = newStore();
		focusChatSession({
			store,
			session: {
				...session,
				sessionId: "chat-9r",
				agentConfigId: "c-9router",
				agentProfileId: "deployer",
			},
		});
		const tab = store.getState().tabs[0];
		const data = Object.values(tab?.panes ?? {})[0]?.data as ChatPaneData;
		expect(data.agent).toEqual({
			id: "claude",
			sessionId: "native-1",
			configId: "c-9router",
		});
		expect(data.agentProfileId).toBe("deployer");
	});

	it("focuses an existing linked pane and clears closed and pending stop flags", () => {
		const store = newStore();
		const linked = newStore();
		focusChatSession({
			store: linked,
			session: { ...session, terminalId: "live-terminal" },
		});
		linked.getState().addTab({
			panes: [{ kind: "terminal", data: { terminalId: "other" } }],
		});
		markChatSessionClosed(session.sessionId);
		addPendingChatStop("workspace-1", session.sessionId);
		expect(focusChatSession({ store, linkedStores: [linked], session })).toBe(
			"focused",
		);
		expect(store.getState().tabs).toHaveLength(0);
		expect(linked.getState().tabs).toHaveLength(2);
		expect(linked.getState().activeTabId).toBe(linked.getState().tabs[0]?.id);
		expect(isChatSessionClosed(session.sessionId)).toBe(false);
		expect(readPendingChatStops("workspace-1")).not.toContain(
			session.sessionId,
		);
	});

	it("reuses a discovered native session only for the same preset", () => {
		const store = newStore();
		focusChatSession({ store, session: { ...session, sessionId: null } });
		expect(focusChatSession({ store, session })).toBe("focused");
		expect(
			focusChatSession({
				store,
				session: { ...session, sessionId: "chat-2", presetId: "codex" },
			}),
		).toBe("added");
	});

	it("adds a chat tab even when a pane shows the same agent session", () => {
		const store = newStore();
		focusChatSession({ store, session });
		store.getState().addTab({
			panes: [{ kind: "terminal", data: { terminalId: "active" } }],
		});
		addChatTab({
			store,
			session: { ...session, sessionId: "chat-resumed", terminalId: "t-2" },
			focus: false,
		});
		const tabs = store.getState().tabs;
		expect(tabs).toHaveLength(3);
		expect(Object.values(tabs[2]?.panes ?? {})[0]?.data).toMatchObject({
			sessionId: "chat-resumed",
			terminalId: "t-2",
			agent: { id: "claude", sessionId: "native-1" },
		});
	});
});
