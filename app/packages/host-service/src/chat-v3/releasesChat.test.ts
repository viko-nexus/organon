import { expect, test } from "bun:test";
import type { LiveSession } from "@organon/chat-runtime";
import { releasesChat } from "./releasesChat";

const CHAT = {
	scopeId: "workspace-1",
	harness: "claude-acp",
	harnessSessionId: "agent-1",
	terminalId: "terminal-1",
};

function live(
	state: Partial<LiveSession["state"]>,
	rest: { scopeId?: string; terminalId?: string } = {},
) {
	return {
		scopeId: "workspace-1",
		terminalId: "terminal-2",
		...rest,
		state: { status: "idle", harness: "claude-acp", ...state },
	} as LiveSession;
}

test("lets go of a chat nothing here runs or waits for", () => {
	const others = [
		live({ harnessSessionId: "agent-2" }),
		live({ harnessSessionId: "agent-1" }, { scopeId: "workspace-2" }),
		live({ harness: "codex-acp" }),
		live({ harnessSessionId: "agent-1", status: "dead" }),
	];
	const waiting = [{ scopeId: "workspace-1", harnessSessionId: "agent-2" }];
	expect(releasesChat(CHAT, others, waiting)).toBe(true);
});

test("keeps a chat that runs here, or may be starting", () => {
	expect(releasesChat(CHAT, [live({ harnessSessionId: "agent-1" })], [])).toBe(
		false,
	);
	expect(releasesChat(CHAT, [live({ status: "starting" })], [])).toBe(false);
	const sameTerminal = live(
		{ harnessSessionId: "agent-3" },
		{ terminalId: "terminal-1" },
	);
	expect(releasesChat(CHAT, [sameTerminal], [])).toBe(false);
});

test("keeps a cut-off chat until its prompts are answered", () => {
	expect(releasesChat(CHAT, [], [CHAT])).toBe(false);
});
