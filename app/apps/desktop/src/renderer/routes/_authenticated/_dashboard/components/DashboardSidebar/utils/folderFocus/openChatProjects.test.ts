import { expect, test } from "bun:test";
import { openChatProjectIds } from "./openChatProjects";

test("chat panes in main and right areas identify both projects even when collapsed", () => {
	const layout = (kind: string) => ({ tabs: [{ panes: { pane: { kind } } }] });
	expect([
		...openChatProjectIds([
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
		]),
	]).toEqual(["school", "organon"]);
});
