import { expect, test } from "bun:test";
import { openChatProjectIds } from "./openChatProjects";

test("historical chat panes without a live binding do not compete with an active project", () => {
	const row = (projectId: string, sessionId: string) => ({
		sidebarState: { projectId, isHidden: false },
		paneLayout: {
			tabs: [{ panes: { pane: { kind: "chat-v3", data: { sessionId } } } }],
		},
	});
	expect([
		...openChatProjectIds(
			[
				row("school", "school-live"),
				row("semarang", "old-idle"),
				row("bandung", "old-stopped"),
			],
			[[{ chatSessionId: "school-live", lastEventType: "Start" }]],
		),
	]).toEqual(["school"]);
});

test("paused restart bindings do not compete with a working chat", () => {
	const row = (projectId: string, sessionId: string) => ({
		sidebarState: { projectId, isHidden: false },
		paneLayout: {
			tabs: [{ panes: { pane: { kind: "chat-v3", data: { sessionId } } } }],
		},
	});
	expect([
		...openChatProjectIds(
			[row("school", "working"), row("old", "paused")],
			[
				[
					{ chatSessionId: "working", lastEventType: "Start" },
					{ chatSessionId: "paused", lastEventType: "Stop" },
				],
			],
		),
	]).toEqual(["school"]);
});

test("chat panes in main and right areas identify both projects even when collapsed", () => {
	const layout = (kind: string) => ({
		tabs: [{ panes: { pane: { kind, data: { sessionId: "live-session" } } } }],
	});
	expect([
		...openChatProjectIds(
			[
				{
					sidebarState: { projectId: "school", isHidden: false },
					paneLayout: layout("chat-v3"),
				},
				{
					sidebarState: { projectId: "organon", isHidden: false },
					rightPaneLayout: layout("chat-v3"),
				},
				{
					sidebarState: { projectId: "old", isHidden: false },
					paneLayout: layout("terminal"),
				},
				{
					sidebarState: { projectId: "hidden", isHidden: true },
					paneLayout: layout("chat-v3"),
				},
			],
			[[{ chatSessionId: "live-session", lastEventType: "PermissionRequest" }]],
		),
	]).toEqual(["school", "organon"]);
});
