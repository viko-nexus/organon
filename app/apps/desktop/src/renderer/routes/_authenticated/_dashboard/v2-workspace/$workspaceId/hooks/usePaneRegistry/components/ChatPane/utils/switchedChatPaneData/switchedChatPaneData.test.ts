import { describe, expect, it } from "bun:test";
import type { ChatPaneData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import {
	MAX_EARLIER_CHATS,
	switchedChatPaneData,
} from "./switchedChatPaneData";

const claudeChat: ChatPaneData = {
	terminalId: "t1",
	sessionId: "s-claude",
	agent: { id: "claude", sessionId: "h1" },
	chatModelId: "opus",
	chatTitle: "Fix login",
};

describe("switchedChatPaneData", () => {
	it("keeps the selected entry independently of its model name", () => {
		const next = switchedChatPaneData(claudeChat, {
			presetId: "claude",
			configId: "router",
			providerEntryKey: "9router:codex",
			model: { id: "cx/gpt-5" },
			modeId: undefined,
			handoffPrompt: null,
			fromLabel: "Claude",
			note: "unused",
		});
		expect(next.providerEntryKey).toBe("9router:codex");
		expect(next.chatTitle).toBe("Fix login");
	});

	it("moves the pane to the new provider and keeps the old chat as earlier history", () => {
		const next = switchedChatPaneData(claudeChat, {
			presetId: "codex",
			model: { id: "gpt-5" },
			modeId: undefined,
			handoffPrompt: "Continue the work from a previous Claude chat. ...",
			fromLabel: "Claude",
			note: "Continued from the Claude chat.",
		});
		expect(next.terminalId).toBe("t1");
		expect(next.sessionId).toBeNull();
		expect(next.agent).toEqual({ id: "codex" });
		expect(next.chatModelId).toBe("gpt-5");
		expect(next.earlierChats).toEqual([
			{ sessionId: "s-claude", label: "Claude" },
		]);
		expect(next.queuedPrompts).toEqual([
			[
				{ type: "text", text: "Continued from the Claude chat." },
				{
					type: "text",
					text: "Continue the work from a previous Claude chat. ...",
					hidden: true,
				},
			],
		]);
	});

	it("an empty chat switches without history or a handoff", () => {
		const next = switchedChatPaneData(
			{ terminalId: "t1", sessionId: null, agent: { id: "claude" } },
			{
				presetId: "codex",
				model: null,
				modeId: "default",
				handoffPrompt: null,
				fromLabel: "Claude",
				note: "unused",
			},
		);
		expect(next.earlierChats).toBeUndefined();
		expect(next.queuedPrompts).toBeUndefined();
		expect(next.chatModeId).toBe("default");
	});

	it("prompts waiting in the old chat's queue follow the handoff", () => {
		const next = switchedChatPaneData(claudeChat, {
			presetId: "codex",
			model: null,
			modeId: undefined,
			handoffPrompt: "handoff",
			fromLabel: "Claude",
			note: "note",
			queued: [[{ type: "text", text: "then add tests" }]],
		});
		expect(next.queuedPrompts?.map((prompt) => prompt[0])).toEqual([
			{ type: "text", text: "note" },
			{ type: "text", text: "then add tests" },
		]);
	});

	it("keeps only the most recent earlier chats", () => {
		const earlierChats = Array.from({ length: MAX_EARLIER_CHATS }, (_, i) => ({
			sessionId: `old-${i}`,
			label: "Claude",
		}));
		const next = switchedChatPaneData(
			{ ...claudeChat, earlierChats },
			{
				presetId: "codex",
				model: null,
				modeId: undefined,
				handoffPrompt: "handoff",
				fromLabel: "Claude",
				note: "note",
			},
		);
		expect(next.earlierChats).toHaveLength(MAX_EARLIER_CHATS);
		expect(next.earlierChats?.at(0)?.sessionId).toBe("old-1");
		expect(next.earlierChats?.at(-1)?.sessionId).toBe("s-claude");
	});
});
