import { Trans } from "@lingui/react/macro";
import type { ReactNode } from "react";
import type { LayerPage } from "renderer/stores/page-layer";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";
import { AgentPositionSection } from "./components/AgentPositionSection";
import { FontSettingSection } from "./components/FontSettingSection";
import { LanguageSection } from "./components/LanguageSection";
import { MarkdownStyleSection } from "./components/MarkdownStyleSection";
import { PageOpenModeSection } from "./components/PageOpenModeSection";
import { ThemeSection } from "./components/ThemeSection";

/**
 * Renders a list of visible sections with automatic border separators.
 * Each section is its own component that owns its data-fetching,
 * so query resolutions in one section don't re-render others.
 */
function SectionList({ children }: { children: ReactNode[] }) {
	const visibleChildren = children.filter(Boolean);
	return (
		<div className="space-y-6">
			{visibleChildren.map((child, i) => (
				<div key={(child as React.ReactElement).key ?? i}>{child}</div>
			))}
		</div>
	);
}

const PAGE_OPEN_MODE_ITEMS: ReadonlyArray<[LayerPage, SettingItemId]> = [
	["pullRequests", SETTING_ITEM_ID.APPEARANCE_OPEN_PULL_REQUESTS],
	["messages", SETTING_ITEM_ID.APPEARANCE_OPEN_MESSAGES],
	["workspaces", SETTING_ITEM_ID.APPEARANCE_OPEN_WORKSPACES],
	["mail", SETTING_ITEM_ID.APPEARANCE_OPEN_MAIL],
	["servers", SETTING_ITEM_ID.APPEARANCE_OPEN_SERVERS],
	["usage", SETTING_ITEM_ID.APPEARANCE_OPEN_USAGE],
];

interface AppearanceSettingsProps {
	visibleItems?: SettingItemId[] | null;
}

export function AppearanceSettings({ visibleItems }: AppearanceSettingsProps) {
	const showTheme = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_THEME,
		visibleItems,
	);
	const showMarkdown = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_MARKDOWN,
		visibleItems,
	);
	const showAgentPosition = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_AGENT_POSITION,
		visibleItems,
	);
	const showEditorFont = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_EDITOR_FONT,
		visibleItems,
	);
	const showTerminalFont = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_TERMINAL_FONT,
		visibleItems,
	);
	const showCustomThemes = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_CUSTOM_THEMES,
		visibleItems,
	);
	const showLanguage = isItemVisible(
		SETTING_ITEM_ID.APPEARANCE_LANGUAGE,
		visibleItems,
	);
	const showThemeSection = showTheme || showCustomThemes;
	const openModePages = PAGE_OPEN_MODE_ITEMS.filter(([, id]) =>
		isItemVisible(id, visibleItems),
	).map(([page]) => page);

	return (
		<div className="p-6 max-w-5xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Appearance</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>Customize how Organon looks on your device</Trans>
				</p>
			</div>

			<SectionList>
				{(showThemeSection ||
					showLanguage ||
					showMarkdown ||
					showAgentPosition) && (
					<div
						key="appearance-card"
						className="rounded-lg border border-border overflow-hidden divide-y divide-border"
					>
						{showThemeSection && <ThemeSection />}
						{showLanguage && <LanguageSection />}
						{showMarkdown && <MarkdownStyleSection />}
						{showAgentPosition && <AgentPositionSection />}
					</div>
				)}
				{openModePages.length > 0 && (
					<div
						key="page-open-modes"
						className="rounded-lg border border-border overflow-hidden"
					>
						<PageOpenModeSection pages={openModePages} />
					</div>
				)}
				{(showEditorFont || showTerminalFont) && (
					<FontSettingSection
						key="typography"
						showEditor={showEditorFont}
						showTerminal={showTerminalFont}
					/>
				)}
			</SectionList>
		</div>
	);
}
