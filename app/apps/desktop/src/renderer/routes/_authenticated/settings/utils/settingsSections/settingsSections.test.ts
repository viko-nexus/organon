import { describe, expect, test } from "bun:test";
import type { SettingsSection } from "renderer/stores/settings-state";
import {
	isCloudAccountSettingsPath,
	isSettingsSectionVisible,
	SETTINGS_SECTION_GROUPS,
	type SettingsSectionVisibility,
} from "./settingsSections";

const items = SETTINGS_SECTION_GROUPS.flatMap((group) => group.items);
const allSections = new Set<SettingsSection>(items.map((item) => item.section));

function visibleSections(overrides: Partial<SettingsSectionVisibility>) {
	const visibility: SettingsSectionVisibility = {
		isMac: true,
		isAdmin: true,
		pluginsEnabled: true,
		allowedSections: allSections,
		...overrides,
	};
	return items
		.filter((item) => isSettingsSectionVisible(item, visibility))
		.map((item) => item.section);
}

describe("isSettingsSectionVisible", () => {
	test("hides a section by platform, role, flag and app variant", () => {
		expect(visibleSections({})).toHaveLength(items.length);
		expect(visibleSections({ isMac: false })).not.toContain("permissions");
		expect(visibleSections({ isAdmin: false })).not.toContain("plugins");
		expect(visibleSections({ pluginsEnabled: false })).not.toContain("plugins");
		expect(
			visibleSections({
				allowedSections: new Set<SettingsSection>(["account", "billing"]),
			}),
		).toEqual(["account", "billing"]);
	});
});

describe("isCloudAccountSettingsPath", () => {
	test("matches the cloud account pages and their subpages only", () => {
		expect(isCloudAccountSettingsPath("/settings/integrations")).toBe(true);
		expect(isCloudAccountSettingsPath("/settings/billing/plans")).toBe(true);
		expect(isCloudAccountSettingsPath("/settings/api-keys")).toBe(true);
		expect(isCloudAccountSettingsPath("/settings/mobile")).toBe(true);
		expect(isCloudAccountSettingsPath("/settings/account")).toBe(false);
		expect(isCloudAccountSettingsPath("/settings/security")).toBe(false);
		expect(isCloudAccountSettingsPath("/settings/teamspace")).toBe(false);
	});
});
