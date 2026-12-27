import { describe, expect, it } from "bun:test";
import {
	appendLaunchesToPaneLayout,
	withLaunchConfigs,
} from "./appendLaunchesToPaneLayout";

describe("appendLaunchesToPaneLayout", () => {
	it("puts an independent agent before the setup terminal and selects it", () => {
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [{ terminalId: "term-1", label: "Workspace Setup" }],
			agents: [
				{ ok: true, kind: "terminal", sessionId: "term-2", label: "Claude" },
			],
		});

		expect(state.tabs.map((tab) => tab.titleOverride)).toEqual([
			"Claude",
			"Workspace Setup",
		]);
		expect(state.activeTabId).toBe(state.tabs[0].id);
	});

	it("opens a chat to start again in front of the setup terminal", () => {
		const chat = {
			terminalId: "chat-1",
			sessionId: null,
			agent: { id: "agy" },
			pendingPrompt: "Fix the build",
		};
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [{ terminalId: "term-1", label: "Workspace Setup" }],
			agents: [{ ok: false, error: "cannot start here", notStarted: true }],
			chats: [chat],
		});

		const [first] = state.tabs;
		expect(state.tabs).toHaveLength(2);
		expect(Object.values(first.panes).map((pane) => pane.data)).toEqual([chat]);
		expect(state.activeTabId).toBe(first.id);
	});

	it("dedupes a chained agent that reuses the setup terminal to one tab", () => {
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [{ terminalId: "term-1", label: "Workspace Setup" }],
			agents: [
				{ ok: true, kind: "terminal", sessionId: "term-1", label: "Claude" },
			],
		});

		expect(state.tabs).toHaveLength(1);
		expect(state.tabs[0].titleOverride).toBe("Workspace Setup");
	});

	it("skips failed agent launches", () => {
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [],
			agents: [{ ok: false, error: "boom" }],
		});

		expect(state.tabs).toHaveLength(0);
	});

	it("opens a chat launch as the first, selected tab before Workspace Setup", () => {
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [{ terminalId: "setup-1", label: "Workspace Setup" }],
			agents: [
				{
					ok: true,
					kind: "terminal",
					sessionId: "terminal-1",
					label: "Claude",
					chatSessionId: "chat-1",
					chatAgentId: "claude",
				},
			],
		});

		const [chatTab, setupTab] = state.tabs;
		const chatPane = chatTab ? Object.values(chatTab.panes)[0] : undefined;
		expect(chatPane?.kind).toBe("chat-v3");
		expect(chatPane?.data).toEqual({
			terminalId: "terminal-1",
			sessionId: "chat-1",
			agent: { id: "claude" },
		});
		expect(setupTab?.titleOverride).toBe("Workspace Setup");
		expect(state.activeTabId).toBe(chatTab?.id);
	});

	it("skips a chat launch whose agent is unknown", () => {
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [],
			agents: [
				{
					ok: true,
					kind: "terminal",
					sessionId: "terminal-1",
					label: "Claude",
					chatSessionId: "chat-1",
				},
			],
		});

		expect(state.tabs).toHaveLength(0);
	});

	it("does not add a second tab for a launch that already has a pane", () => {
		const first = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [{ terminalId: "setup-1", label: "Workspace Setup" }],
			agents: [],
		});
		const again = appendLaunchesToPaneLayout({
			existing: first,
			terminals: [{ terminalId: "setup-1", label: "Workspace Setup" }],
			agents: [],
		});

		expect(again.tabs).toHaveLength(1);
	});

	it("opens a created chat on its launch config, model and effort, as a chat panel switch does", () => {
		const agents = withLaunchConfigs(
			[
				{
					ok: true as const,
					kind: "terminal" as const,
					sessionId: "term-9",
					label: "9Router",
					chatSessionId: "chat-9",
					chatAgentId: "claude",
				},
				{ ok: false as const, error: "boom" },
				{
					ok: true as const,
					kind: "terminal" as const,
					sessionId: "term-c",
					label: "Claude",
					chatSessionId: "chat-c",
					chatAgentId: "claude",
				},
			],
			[
				{ agent: "cfg-9router", model: "antigravity" },
				{ agent: "cfg-x" },
				{ agent: "claude", model: "opus", effort: "high" },
			],
		);
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [],
			agents,
		});
		const panes = state.tabs.map(
			(tab) =>
				Object.values(tab.panes)[0]?.data as {
					agent?: unknown;
					chatModelId?: string;
					chatEffortId?: string;
				},
		);
		expect(
			panes.map(({ agent, chatModelId, chatEffortId }) => ({
				agent,
				chatModelId,
				chatEffortId,
			})),
		).toEqual([
			{
				agent: { id: "claude", configId: "cfg-9router" },
				chatModelId: "antigravity",
				chatEffortId: undefined,
			},
			{ agent: { id: "claude" }, chatModelId: "opus", chatEffortId: "high" },
		]);
	});

	it("keeps a created chat's prompt for a fresh start, but not half of one with attachments", () => {
		const created = (id: string) => ({
			ok: true as const,
			kind: "terminal" as const,
			sessionId: `term-${id}`,
			label: "Antigravity",
			chatSessionId: `chat-${id}`,
			chatAgentId: "agy",
		});
		const state = appendLaunchesToPaneLayout({
			existing: undefined,
			terminals: [],
			agents: withLaunchConfigs(
				[created("a"), created("b"), created("c")],
				[
					{ agent: "agy", prompt: "Fix the build" },
					{ agent: "agy", prompt: "Read this", attachmentIds: ["att-1"] },
					{ agent: "agy", prompt: "  " },
				],
			),
		});
		expect(
			state.tabs.map(
				(tab) =>
					(Object.values(tab.panes)[0]?.data as { launchPrompt?: string })
						.launchPrompt,
			),
		).toEqual(["Fix the build", undefined, undefined]);
	});
});
