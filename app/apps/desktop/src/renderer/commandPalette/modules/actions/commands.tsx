import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { errorMessage } from "@organon/i18n/errors";
import { toast } from "@organon/ui/sonner";
import {
	AppWindowIcon,
	BellIcon,
	BellOffIcon,
	CircleCheckIcon,
	DownloadIcon,
	KeyboardIcon,
	PaletteIcon,
	PanelLeftIcon,
	PanelRightIcon,
	RefreshCwIcon,
	SparklesIcon,
	StarIcon,
	TriangleAlertIcon,
} from "lucide-react";
import { releaseNotesQuery } from "renderer/components/SidebarCardSlot";
import { previewStarNagOnboardingToast } from "renderer/components/StarNagToast";
import { env } from "renderer/env.renderer";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { electronQueryClient } from "renderer/providers/ElectronTRPCProvider";
import { useReleaseNotesCardStore } from "renderer/stores/release-notes-card";
import { useRightSidebarToggleIntent } from "renderer/stores/right-sidebar-toggle-intent";
import { useStarNagStore } from "renderer/stores/star-nag";
import { SYSTEM_THEME_ID, useThemeStore } from "renderer/stores/theme/store";
import { useWorkspaceSidebarStore } from "renderer/stores/workspace-sidebar-state";
import type { Command, CommandProvider } from "../../core/types";
import { ThemeFrame } from "../../ui/ThemeFrame/ThemeFrame";
import { checkResourcesCommand, openUsageCommand } from "../resources/commands";

function cycleTheme(): void {
	const current = useThemeStore.getState().activeThemeId;
	const next =
		current === "light"
			? "dark"
			: current === "dark"
				? SYSTEM_THEME_ID
				: "light";
	useThemeStore.getState().setTheme(next);
}

async function toggleNotificationSoundsMuted(
	currentlyMuted: boolean,
): Promise<void> {
	await electronTrpcClient.settings.setNotificationSoundsMuted.mutate({
		muted: !currentlyMuted,
	});
	await electronQueryClient.invalidateQueries({
		queryKey: [["settings", "getNotificationSoundsMuted"]],
	});
}

export const actionsProvider: CommandProvider = {
	id: "actions",
	provide: (context) => {
		const commands: Command[] = [
			{
				id: "actions.toggleTheme",
				title: msg({
					message: "Toggle theme",
				}),
				section: "actions",
				icon: PaletteIcon,
				keywords: ["dark", "light", "appearance", "color"],
				run: () => cycleTheme(),
				renderFrame: () => <ThemeFrame />,
			},
			{
				id: "actions.toggleNotificationSounds",
				title: context.notificationSoundsMuted
					? msg({
							message: "Unmute notifications",
						})
					: msg({
							message: "Mute notifications",
						}),
				section: "actions",
				icon: context.notificationSoundsMuted ? BellIcon : BellOffIcon,
				keywords: ["dnd", "silence", "notifications", "ringtone"],
				run: () =>
					toggleNotificationSoundsMuted(context.notificationSoundsMuted),
			},
			openUsageCommand,
			checkResourcesCommand,
			{
				id: "actions.toggleLeftSidebar",
				title: msg({
					message: "Toggle left sidebar",
				}),
				section: "actions",
				icon: PanelLeftIcon,
				hotkeyId: "TOGGLE_WORKSPACE_SIDEBAR",
				run: () => useWorkspaceSidebarStore.getState().toggleCollapsed(),
			},
		];

		if (context.workspace) {
			commands.push({
				id: "actions.toggleRightSidebar",
				title: msg({
					message: "Toggle right sidebar",
				}),
				section: "actions",
				icon: PanelRightIcon,
				hotkeyId: "TOGGLE_SIDEBAR",
				run: () => useRightSidebarToggleIntent.getState().request(),
			});
		}

		commands.push(
			{
				id: "actions.showShortcuts",
				title: msg({
					message: "Show keyboard shortcuts",
				}),
				section: "actions",
				icon: KeyboardIcon,
				hotkeyId: "SHOW_HOTKEYS",
				keywords: ["hotkeys"],
				run: (ctx) => ctx.navigate("/settings/keyboard"),
			},
			{
				id: "actions.checkUpdates",
				title: msg({
					message: "Check for updates",
				}),
				section: "actions",
				icon: RefreshCwIcon,
				keywords: ["update", "upgrade"],
				run: async () => {
					try {
						await electronTrpcClient.autoUpdate.checkInteractive.mutate();
					} catch (error) {
						const message = errorMessage(error);
						toast.error(
							i18n._({
								...msg({
									message: "Failed to check for updates: {message}",
								}),
								values: { message },
							}),
						);
					}
				},
			},
			{
				id: "actions.newWindow",
				title: msg({
					message: "New window",
				}),
				section: "actions",
				icon: AppWindowIcon,
				keywords: ["open", "multi"],
				run: async () => {
					try {
						await electronTrpcClient.window.openNew.mutate();
					} catch (error) {
						const message = errorMessage(error);
						toast.error(
							i18n._({
								...msg({
									message: "Failed to open new window: {message}",
								}),
								values: { message },
							}),
						);
					}
				},
			},
		);

		if (env.NODE_ENV === "development") {
			commands.push(
				{
					id: "dev.simulateUpdateDownloading",
					title: msg({
						message: "Simulate update: downloading",
					}),
					section: "dev",
					icon: DownloadIcon,
					keywords: ["update", "dev", "simulate", "test"],
					run: async () => {
						await electronTrpcClient.autoUpdate.simulateDownloading.mutate();
					},
				},
				{
					id: "dev.simulateUpdateReady",
					title: msg({
						message: "Simulate update: ready",
					}),
					section: "dev",
					icon: CircleCheckIcon,
					keywords: ["update", "dev", "simulate", "test"],
					run: async () => {
						await electronTrpcClient.autoUpdate.simulateReady.mutate();
					},
				},
				{
					id: "dev.simulateUpdateError",
					title: msg({
						message: "Simulate update: error",
					}),
					section: "dev",
					icon: TriangleAlertIcon,
					keywords: ["update", "dev", "simulate", "test"],
					run: async () => {
						await electronTrpcClient.autoUpdate.simulateError.mutate();
					},
				},
				{
					id: "dev.previewStarNagToast",
					title: msg({
						message: "Preview: GitHub star nag toast",
					}),
					section: "dev",
					icon: StarIcon,
					keywords: ["star", "github", "nag", "dev", "preview", "test"],
					run: () => previewStarNagOnboardingToast(),
				},
				{
					id: "dev.previewReleaseNotesCard",
					title: msg({ message: "Preview: release notes card" }),
					section: "dev",
					icon: SparklesIcon,
					keywords: ["release", "notes", "changelog", "dev", "preview", "test"],
					run: async () => {
						const url = env.NEXT_PUBLIC_MARKETING_URL;
						const data = await electronQueryClient
							.fetchQuery(releaseNotesQuery)
							.catch(() => null);
						if (!data?.releases.length) {
							toast.error(
								i18n._(msg({ message: `No release notes at ${url}` })),
							);
							return;
						}
						useReleaseNotesCardStore.getState().setPreviewing(true);
					},
				},
				{
					id: "dev.resetStarNagState",
					title: msg({
						message: "Reset GitHub star nag state",
					}),
					section: "dev",
					icon: RefreshCwIcon,
					keywords: ["star", "github", "nag", "dev", "reset", "test"],
					run: () => {
						useStarNagStore.setState({
							completed: false,
							completedAt: null,
							deferredUntil: null,
						});
						toast.info(
							i18n._(
								msg({
									message:
										"Star nag reset — eligible again on the empty state and onboarding toast",
								}),
							),
						);
					},
				},
			);
		}

		return commands;
	},
};
