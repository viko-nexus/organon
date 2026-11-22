import { describe, expect, test } from "bun:test";
import { closeLinkTab, MAX_LINK_TABS, openLinkTab } from "./link-tabs";

const tab = (id: string) => ({ id, url: `https://${id}.test/`, title: "" });

describe("openLinkTab", () => {
	test("adds the link as the last tab and makes it active", () => {
		const next = openLinkTab({ tabs: [tab("a")], active: null }, tab("b"));
		expect(next.tabs.map((t) => t.id)).toEqual(["a", "b"]);
		expect(next.active).toBe("b");
	});

	test("drops the oldest tab past the limit", () => {
		const tabs = Array.from({ length: MAX_LINK_TABS }, (_, i) => tab(`t${i}`));
		const next = openLinkTab({ tabs, active: "t0" }, tab("new"));
		expect(next.tabs).toHaveLength(MAX_LINK_TABS);
		expect(next.tabs[0]?.id).toBe("t1");
		expect(next.active).toBe("new");
	});
});

describe("closeLinkTab", () => {
	test("closing the active tab shows its left neighbour, or the page", () => {
		expect(
			closeLinkTab({ tabs: [tab("a"), tab("b")], active: "b" }, "b").active,
		).toBe("a");
		expect(closeLinkTab({ tabs: [tab("a")], active: "a" }, "a")).toEqual({
			tabs: [],
			active: null,
		});
	});

	test("closing the first link tab while it shows goes back to the page", () => {
		expect(
			closeLinkTab({ tabs: [tab("a"), tab("b")], active: "a" }, "a"),
		).toEqual({ tabs: [tab("b")], active: null });
	});

	test("closing another tab keeps the active one", () => {
		expect(
			closeLinkTab({ tabs: [tab("a"), tab("b")], active: "b" }, "a"),
		).toEqual({ tabs: [tab("b")], active: "b" });
	});
});
