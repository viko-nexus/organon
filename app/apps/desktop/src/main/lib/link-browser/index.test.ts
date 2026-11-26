import { expect, mock, test } from "bun:test";

// The real download manager needs the local database, which tests do not have.
mock.module("main/lib/browser/download-manager", () => ({
	downloadManager: { watchSession: () => {} },
}));

const { linkBrowserEvents, openLinkFrom } = await import(".");
type LinkBrowserEvent = import(".").LinkBrowserEvent;

test("Open Link in New Tab opens a tab whatever the owner chose for clicks", () => {
	const events: LinkBrowserEvent[] = [];
	const listener = (event: LinkBrowserEvent) => events.push(event);
	linkBrowserEvents.on("event", listener);
	try {
		openLinkFrom("messages", "https://app.notion.com/p/abc", "tab");
		openLinkFrom("messages", "javascript:alert(1)", "tab");
	} finally {
		linkBrowserEvents.off("event", listener);
	}
	expect(events).toEqual([
		{
			type: "open",
			url: "https://app.notion.com/p/abc",
			source: "messages",
			mode: "tab",
		},
	]);
});

test("a Google redirect link opens the page it points to", () => {
	const events: LinkBrowserEvent[] = [];
	const listener = (event: LinkBrowserEvent) => events.push(event);
	linkBrowserEvents.on("event", listener);
	try {
		openLinkFrom(
			"messages",
			"https://www.google.com/url?q=https://app.notion.com/p/abc&sa=D",
			"tab",
		);
	} finally {
		linkBrowserEvents.off("event", listener);
	}
	expect(events.map((event) => event.url)).toEqual([
		"https://app.notion.com/p/abc",
	]);
});
