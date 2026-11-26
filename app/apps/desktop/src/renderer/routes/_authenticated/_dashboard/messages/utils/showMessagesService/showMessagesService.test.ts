import { afterEach, expect, test } from "bun:test";
import { useLinkBrowserStore } from "renderer/stores/link-browser";
import { showMessagesService } from "./showMessagesService";

afterEach(() => {
	useLinkBrowserStore.setState({
		tabs: {
			mail: { tabs: [], active: null },
			messages: { tabs: [], active: null },
		},
	});
});

test("picking an account brings its page in front of an open link tab", () => {
	useLinkBrowserStore.getState().openTab("messages", "https://example.com/");
	expect(useLinkBrowserStore.getState().tabs.messages.active).not.toBeNull();

	const visited: string[] = [];
	showMessagesService("whatsapp-1", (key) => visited.push(key));

	expect(visited).toEqual(["whatsapp-1"]);
	const { tabs, active } = useLinkBrowserStore.getState().tabs.messages;
	expect(active).toBeNull();
	expect(tabs).toHaveLength(1);
});
