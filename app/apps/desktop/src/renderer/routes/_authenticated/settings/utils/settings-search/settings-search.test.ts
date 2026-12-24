import { describe, expect, it } from "bun:test";
import {
	getOfferedSections,
	getVisibleItemsForSection,
	getVisibleMatchCountBySection,
	SETTING_ITEM_ID,
	type SettingsItem,
	searchSettings,
} from "./settings-search";

function getIds(items: SettingsItem[]): string[] {
	return items.map((item) => item.id);
}

describe("settings search - font settings", () => {
	it('searching "font" returns both APPEARANCE_EDITOR_FONT and APPEARANCE_TERMINAL_FONT', () => {
		const results = searchSettings("font");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT);
	});

	it('searching "terminal font" returns APPEARANCE_TERMINAL_FONT', () => {
		const results = searchSettings("terminal font");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT);
	});

	it('searching "editor" returns APPEARANCE_EDITOR_FONT', () => {
		const results = searchSettings("editor");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT);
	});

	it('searching "monospace" returns both font items', () => {
		const results = searchSettings("monospace");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT);
	});

	it('searching "Editor Font" is case-insensitive', () => {
		const results = searchSettings("Editor Font");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT);
	});

	it("normalizes whitespace between search terms", () => {
		const results = searchSettings("  terminal   font  ");
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT);
	});

	it("empty search returns all settings items", () => {
		const results = searchSettings("");
		expect(results.length).toBeGreaterThan(0);
		const ids = getIds(results);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT);
		expect(ids).toContain(SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT);
	});

	it("font items have correct section", () => {
		const results = searchSettings("font");
		const editorFont = results.find(
			(r) => r.id === SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT,
		);
		const terminalFont = results.find(
			(r) => r.id === SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT,
		);

		expect(editorFont?.section).toBe("appearance");
		expect(terminalFont?.section).toBe("appearance");
	});
});

describe("settings search - hosts", () => {
	it('searching "delete host" returns the host deletion setting', () => {
		const ids = getIds(searchSettings("delete host"));

		expect(ids).toContain(SETTING_ITEM_ID.HOST_DELETE);
	});
});

describe("settings search - usage in sidebar", () => {
	it('searching "sidebar" in Usage returns the usage-in-sidebar switch', () => {
		const ids = getVisibleItemsForSection({
			section: "usage",
			searchQuery: "sidebar",
		});
		expect(ids).toContain(SETTING_ITEM_ID.USAGE_IN_SIDEBAR);
	});

	it('searching "shortcut" matches the usage-in-sidebar item', () => {
		const ids = getIds(searchSettings("shortcut"));
		expect(ids).toContain(SETTING_ITEM_ID.USAGE_IN_SIDEBAR);
	});

	it("lists the usage-in-sidebar switch in Usage without a search", () => {
		const ids = getVisibleItemsForSection({
			section: "usage",
			searchQuery: "",
		});
		expect(ids).toContain(SETTING_ITEM_ID.USAGE_IN_SIDEBAR);
	});
});

describe("settings search - quota rings switch", () => {
	it('searching "quota" matches the quota rings switch', () => {
		const ids = getIds(searchSettings("quota"));
		expect(ids).toContain(SETTING_ITEM_ID.USAGE_RAIL_RINGS);
	});

	it("lists the quota rings switch in Usage without a search", () => {
		const ids = getVisibleItemsForSection({
			section: "usage",
			searchQuery: "",
		});
		expect(ids).toContain(SETTING_ITEM_ID.USAGE_RAIL_RINGS);
	});
});

describe("settings search - auto save", () => {
	it('lists Auto Save when searching "onFocusChange"', () => {
		const ids = getVisibleItemsForSection({
			section: "files",
			searchQuery: "onFocusChange",
		});
		expect(ids).toContain(SETTING_ITEM_ID.BEHAVIOR_FILE_AUTO_SAVE);
	});

	it.each([
		"after delay",
		"on focus change",
		"on window change",
	])('lists Auto Save when searching "%s"', (searchQuery) => {
		const ids = getVisibleItemsForSection({
			section: "files",
			searchQuery,
		});
		expect(ids).toContain(SETTING_ITEM_ID.BEHAVIOR_FILE_AUTO_SAVE);
	});
});

describe("settings search - cloud account sections", () => {
	const cloudAccountSections = [
		"mobile",
		"organization",
		"teams",
		"integrations",
		"billing",
		"apikeys",
		"agentAccounts",
		"connections",
	] as const;

	it("never offers sections that need the upstream cloud account", () => {
		const offered = getOfferedSections();
		for (const section of cloudAccountSections) {
			expect(offered.has(section)).toBe(false);
		}
		expect(offered.has("account")).toBe(true);
		expect(offered.has("servers")).toBe(true);
	});

	it("does not count their matches", () => {
		expect(getVisibleMatchCountBySection("iPhone").mobile).toBeUndefined();
		expect(
			getVisibleMatchCountBySection("subscription").billing,
		).toBeUndefined();
	});
});

describe("settings search - plugins visibility", () => {
	it("excludes plugin matches unless the plugins section is visible", () => {
		expect(
			getVisibleMatchCountBySection("marketplace", false).plugins,
		).toBeUndefined();
		expect(
			getVisibleMatchCountBySection("marketplace", true).plugins,
		).toBeGreaterThan(0);
	});
});

describe("settings search - providers", () => {
	it('"default provider", "custom provider" and "accounts" find the Providers page', () => {
		for (const query of ["default provider", "custom provider"]) {
			expect(getIds(searchSettings(query))).toContain(
				SETTING_ITEM_ID.PROVIDERS_ACCOUNTS,
			);
		}
		expect(getIds(searchSettings("accounts"))).toContain(
			SETTING_ITEM_ID.PROVIDERS_ACCOUNTS,
		);
	});
});

describe("settings search - sidebar page open modes", () => {
	const openModeIds = [
		SETTING_ITEM_ID.APPEARANCE_OPEN_PULL_REQUESTS,
		SETTING_ITEM_ID.APPEARANCE_OPEN_MESSAGES,
		SETTING_ITEM_ID.APPEARANCE_OPEN_WORKSPACES,
		SETTING_ITEM_ID.APPEARANCE_OPEN_MAIL,
		SETTING_ITEM_ID.APPEARANCE_OPEN_SERVERS,
		SETTING_ITEM_ID.APPEARANCE_OPEN_USAGE,
	];

	it('"full page" and "layer" find all six, in Appearance', () => {
		for (const query of ["full page", "layer"]) {
			const results = searchSettings(query).filter((item) =>
				openModeIds.includes(item.id as (typeof openModeIds)[number]),
			);
			expect(results).toHaveLength(6);
			expect(results.every((item) => item.section === "appearance")).toBe(true);
		}
	});

	it('"mail layer" finds the Mail choice', () => {
		expect(getIds(searchSettings("mail layer"))).toContain(
			SETTING_ITEM_ID.APPEARANCE_OPEN_MAIL,
		);
	});
});
