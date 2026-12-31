import type { MessageDescriptor } from "@lingui/core";
import { msg } from "@lingui/core/macro";
import type { ElementType } from "react";
import {
	HiOutlineAdjustmentsHorizontal,
	HiOutlineBeaker,
	HiOutlineBell,
	HiOutlineChartBar,
	HiOutlineChatBubbleLeftRight,
	HiOutlineCommandLine,
	HiOutlineComputerDesktop,
	HiOutlineCpuChip,
	HiOutlineDocumentText,
	HiOutlineEnvelope,
	HiOutlineFolder,
	HiOutlineGlobeAlt,
	HiOutlineLockClosed,
	HiOutlinePaintBrush,
	HiOutlineServerStack,
	HiOutlineShieldCheck,
	HiOutlineSquares2X2,
	HiOutlineUser,
} from "react-icons/hi2";
import { LuGitBranch, LuKeyboard } from "react-icons/lu";
import { greekIcon } from "renderer/components/icons/GreekIcon";
import type { SettingsSection } from "renderer/stores/settings-state";

export type SettingsRoute =
	| "/settings/account"
	| "/settings/appearance"
	| "/settings/ringtones"
	| "/settings/messages"
	| "/settings/mail"
	| "/settings/servers"
	| "/usage"
	| "/settings/providers"
	| "/settings/agent-profiles"
	| "/settings/keyboard"
	| "/settings/behavior"
	| "/settings/browser"
	| "/settings/git"
	| "/settings/agents"
	| "/settings/terminal"
	| "/settings/files"
	| "/settings/experimental"
	| "/settings/plugins"
	| "/settings/security"
	| "/settings/permissions"
	| "/settings/projects"
	| "/settings/hosts";

export interface SettingsSectionItem {
	id: SettingsRoute;
	section: SettingsSection;
	label: MessageDescriptor;
	icon: ElementType<{ className?: string }>;
	keywords?: string[];
	macOnly?: boolean;
	adminOnly?: boolean;
	/** Content wants the full pane width instead of the default centered max-w-4xl column. */
	fullWidth?: boolean;
}

export interface SettingsSectionGroup {
	label: MessageDescriptor;
	items: SettingsSectionItem[];
}

/** The settings sidebar and the command palette both list these. */
export const SETTINGS_SECTION_GROUPS: SettingsSectionGroup[] = [
	{
		label: msg({
			message: "Personal",
		}),
		items: [
			{
				id: "/settings/account",
				section: "account",
				label: msg({
					message: "Account",
				}),
				icon: HiOutlineUser,
			},
			{
				id: "/settings/appearance",
				section: "appearance",
				label: msg({
					message: "Appearance",
				}),
				icon: HiOutlinePaintBrush,
				keywords: ["theme", "color"],
			},
			{
				id: "/settings/ringtones",
				section: "ringtones",
				label: msg({
					message: "Notifications",
				}),
				icon: HiOutlineBell,
				keywords: ["ringtones", "sounds"],
			},
			{
				id: "/settings/messages",
				section: "messages",
				label: msg({
					message: "Messages",
				}),
				icon: HiOutlineChatBubbleLeftRight,
				keywords: ["whatsapp", "telegram", "google chat", "chat"],
			},
			{
				id: "/settings/mail",
				section: "mail",
				label: msg({
					message: "Mail",
				}),
				icon: HiOutlineEnvelope,
				keywords: ["email", "gmail", "yahoo", "imap", "smtp"],
			},
			{
				id: "/settings/servers",
				section: "servers",
				label: msg({
					message: "Servers",
				}),
				icon: HiOutlineServerStack,
				keywords: ["server", "vps", "ssh", "monitor"],
			},
			{
				// Opens the Usage page beside the workspace, outside Settings.
				id: "/usage",
				section: "usage",
				label: msg({
					message: "Usage",
				}),
				icon: HiOutlineChartBar,
				keywords: ["tokens", "cost", "quota", "cpu", "memory", "resources"],
			},
		],
	},
	// After OpenBot's settings: providers and what agents know, in one group (D-93).
	{
		label: msg({
			message: "Agents",
		}),
		items: [
			{
				id: "/settings/providers",
				section: "providers",
				label: msg({
					message: "Providers",
				}),
				icon: greekIcon("providers"),
				keywords: [
					"accounts",
					"sign-in",
					"fallback",
					"claude",
					"codex",
					"9router",
				],
				fullWidth: true,
			},
			{
				id: "/settings/agent-profiles",
				section: "agentProfiles",
				label: msg({
					message: "Agents",
				}),
				icon: greekIcon("agents"),
				keywords: ["agent", "agents", "brain", "model", "title", "description"],
				fullWidth: true,
			},
		],
	},
	{
		label: msg({
			message: "Editor & Workflow",
		}),
		items: [
			{
				id: "/settings/behavior",
				section: "behavior",
				label: msg({
					message: "General",
				}),
				icon: HiOutlineAdjustmentsHorizontal,
				keywords: ["behavior"],
			},
			{
				id: "/settings/keyboard",
				section: "keyboard",
				label: msg({
					message: "Keyboard",
				}),
				icon: LuKeyboard,
				keywords: ["hotkeys", "shortcuts"],
			},
			{
				id: "/settings/git",
				section: "git",
				label: msg({
					message: "Git & Worktrees",
				}),
				icon: LuGitBranch,
			},
			{
				id: "/settings/agents",
				section: "agents",
				label: msg({
					message: "Agent commands",
				}),
				icon: HiOutlineCpuChip,
				fullWidth: true,
			},
			{
				id: "/settings/terminal",
				section: "terminal",
				label: msg({
					message: "Terminal",
				}),
				icon: HiOutlineCommandLine,
				keywords: ["terminal scripts", "scripts", "presets", "commands"],
			},
			{
				id: "/settings/files",
				section: "files",
				label: msg({
					message: "Files & Editor",
				}),
				icon: HiOutlineDocumentText,
				keywords: ["links", "files", "folders", "editor", "auto save"],
			},
			{
				id: "/settings/browser",
				section: "browser",
				label: msg({
					message: "Browser",
				}),
				icon: HiOutlineGlobeAlt,
			},
		],
	},
	{
		label: msg({
			message: "Organization",
		}),
		items: [
			{
				id: "/settings/projects",
				section: "project",
				label: msg({
					message: "Projects",
				}),
				icon: HiOutlineFolder,
				fullWidth: true,
			},
			{
				id: "/settings/hosts",
				section: "hosts",
				label: msg({
					message: "Hosts",
				}),
				icon: HiOutlineComputerDesktop,
				fullWidth: true,
			},
			{
				id: "/settings/plugins",
				section: "plugins",
				label: msg({
					message: "Plugins",
				}),
				icon: HiOutlineSquares2X2,
				adminOnly: true,
			},
		],
	},
	{
		label: msg({
			message: "System",
		}),
		items: [
			{
				id: "/settings/security",
				section: "security",
				label: msg({
					message: "Remote Access",
				}),
				icon: HiOutlineLockClosed,
				keywords: [
					"security",
					"screen sharing",
					"cloudflare",
					"tailscale",
					"awake",
				],
			},
			{
				id: "/settings/permissions",
				section: "permissions",
				label: msg({
					message: "Permissions",
				}),
				icon: HiOutlineShieldCheck,
				macOnly: true,
			},
			{
				id: "/settings/experimental",
				section: "experimental",
				label: msg({
					message: "Experimental",
				}),
				icon: HiOutlineBeaker,
			},
		],
	},
];

/**
 * Settings sections whose content wants the full pane width instead of the
 * default centered max-w-4xl column — read by the Settings layout so a new
 * full-width section only needs to be marked here, not also in a second,
 * disconnected path list.
 */
export const FULL_WIDTH_SECTION_PATHS: readonly string[] =
	SETTINGS_SECTION_GROUPS.flatMap((group) =>
		group.items.filter((item) => item.fullWidth).map((item) => item.id),
	);

export interface SettingsSectionVisibility {
	isMac: boolean;
	isAdmin: boolean;
	pluginsEnabled: boolean;
	allowedSections: ReadonlySet<SettingsSection>;
}

export function isSettingsSectionVisible(
	item: SettingsSectionItem,
	visibility: SettingsSectionVisibility,
): boolean {
	return (
		(!item.macOnly || visibility.isMac) &&
		(item.section !== "plugins" || visibility.pluginsEnabled) &&
		(!item.adminOnly || visibility.isAdmin) &&
		visibility.allowedSections.has(item.section)
	);
}
