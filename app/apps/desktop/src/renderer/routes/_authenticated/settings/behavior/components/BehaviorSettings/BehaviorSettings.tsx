import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { type ChangesOpenTarget, useSettings } from "renderer/stores/settings";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";
import { KeepScreenOnSetting } from "../KeepScreenOnSetting";
import { OpenAtLoginSetting } from "../OpenAtLoginSetting";
import { ResourceGuardSetting } from "../ResourceGuardSetting";
import { AcpChatSetting } from "./components/AcpChatSetting";
import { AgentSessionPlacementSetting } from "./components/AgentSessionPlacementSetting";
import { ChatRetentionSetting } from "./components/ChatRetentionSetting";
import { ClaudeInstructionsSetting } from "./components/ClaudeInstructionsSetting";
import { GithubStarRow } from "./components/GithubStarRow";
import { KeepPagesLoadedSetting } from "./components/KeepPagesLoadedSetting";
import { MemoryAutoUpdateSetting } from "./components/MemoryAutoUpdateSetting";
import { NineRouterSetting } from "./components/NineRouterSetting";
import { PromptSuggestionsSetting } from "./components/PromptSuggestionsSetting";
import { SkillLearningSetting } from "./components/SkillLearningSetting";

interface BehaviorSettingsProps {
	visibleItems?: SettingItemId[] | null;
}

export function BehaviorSettings({ visibleItems }: BehaviorSettingsProps) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const showConfirmQuit = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_CONFIRM_QUIT,
		visibleItems,
	);
	const showChangesOpenTarget = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_CHANGES_OPEN_TARGET,
		visibleItems,
	);
	const showResourceMonitor = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_RESOURCE_MONITOR,
		visibleItems,
	);
	const showDictation = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_DICTATION,
		visibleItems,
	);
	const showOrganonAnywhere = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_ORGANON_ANYWHERE,
		visibleItems,
	);
	const showStarGithub = isItemVisible(
		SETTING_ITEM_ID.BEHAVIOR_STAR_GITHUB,
		visibleItems,
	);

	const utils = electronTrpc.useUtils();
	const changesOpenTarget = useSettings((s) => s.changesOpenTarget);
	const dictationEnabled = useSettings((s) => s.dictationEnabled);
	const organonAnywhereShown = useSettings((s) => s.showOrganonAnywhereButton);
	const updateSetting = useSettings((s) => s.update);

	const { data: confirmOnQuit, isLoading: isConfirmLoading } =
		electronTrpc.settings.getConfirmOnQuit.useQuery();
	const setConfirmOnQuit = electronTrpc.settings.setConfirmOnQuit.useMutation({
		onMutate: async ({ enabled }) => {
			await utils.settings.getConfirmOnQuit.cancel();
			const previous = utils.settings.getConfirmOnQuit.getData();
			utils.settings.getConfirmOnQuit.setData(undefined, enabled);
			return { previous };
		},
		onError: (_err, _vars, context) => {
			if (context?.previous !== undefined) {
				utils.settings.getConfirmOnQuit.setData(undefined, context.previous);
			}
		},
		onSettled: () => {
			utils.settings.getConfirmOnQuit.invalidate();
		},
	});

	const handleConfirmToggle = (enabled: boolean) => {
		setConfirmOnQuit.mutate({ enabled });
	};

	const { data: resourceMonitorEnabled, isLoading: isResourceMonitorLoading } =
		electronTrpc.settings.getShowResourceMonitor.useQuery();
	const setShowResourceMonitor =
		electronTrpc.settings.setShowResourceMonitor.useMutation({
			onMutate: async ({ enabled }) => {
				await utils.settings.getShowResourceMonitor.cancel();
				const previous = utils.settings.getShowResourceMonitor.getData();
				utils.settings.getShowResourceMonitor.setData(undefined, enabled);
				return { previous };
			},
			onError: (_err, _vars, context) => {
				if (context?.previous !== undefined) {
					utils.settings.getShowResourceMonitor.setData(
						undefined,
						context.previous,
					);
				}
			},
			onSettled: () => {
				utils.settings.getShowResourceMonitor.invalidate();
			},
		});

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>General</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>Configure general app preferences</Trans>
				</p>
			</div>

			<div className="space-y-6">
				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_OPEN_AT_LOGIN,
					visibleItems,
				) && <OpenAtLoginSetting searchQuery={searchQuery} />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_KEEP_SCREEN_ON,
					visibleItems,
				) && <KeepScreenOnSetting searchQuery={searchQuery} />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_RESOURCE_GUARD,
					visibleItems,
				) && <ResourceGuardSetting searchQuery={searchQuery} />}

				{showConfirmQuit && (
					<div className="flex items-center justify-between">
						<div className="space-y-0.5">
							<Label htmlFor="confirm-on-quit" className="text-sm font-medium">
								<HighlightText
									text={t({
										message: "Confirm before quitting",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>Show a confirmation dialog when quitting the app</Trans>
							</p>
						</div>
						<Switch
							id="confirm-on-quit"
							checked={confirmOnQuit ?? true}
							onCheckedChange={handleConfirmToggle}
							disabled={isConfirmLoading || setConfirmOnQuit.isPending}
						/>
					</div>
				)}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_AGENT_SESSION_PLACEMENT,
					visibleItems,
				) && <AgentSessionPlacementSetting searchQuery={searchQuery} />}

				{isItemVisible(SETTING_ITEM_ID.BEHAVIOR_ACP_CHAT, visibleItems) && (
					<AcpChatSetting />
				)}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_PROMPT_SUGGESTIONS,
					visibleItems,
				) && <PromptSuggestionsSetting />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_KEEP_PAGES_LOADED,
					visibleItems,
				) && <KeepPagesLoadedSetting />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_MEMORY_AUTO_UPDATE,
					visibleItems,
				) && <MemoryAutoUpdateSetting />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_SKILL_LEARNING,
					visibleItems,
				) && <SkillLearningSetting />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_CHAT_RETENTION,
					visibleItems,
				) && <ChatRetentionSetting />}

				{isItemVisible(
					SETTING_ITEM_ID.BEHAVIOR_CLAUDE_INSTRUCTIONS,
					visibleItems,
				) && <ClaudeInstructionsSetting />}

				{isItemVisible(SETTING_ITEM_ID.BEHAVIOR_NINE_ROUTER, visibleItems) && (
					<NineRouterSetting />
				)}

				{showChangesOpenTarget && (
					<div className="flex items-center justify-between">
						<div className="space-y-0.5">
							<Label
								htmlFor="changes-open-target"
								className="text-sm font-medium"
							>
								<HighlightText
									text={t({
										message: "Changes open target",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Choose how the Changes view opens from the top bar
								</Trans>
							</p>
						</div>
						<Select
							value={changesOpenTarget}
							onValueChange={(value) =>
								updateSetting("changesOpenTarget", value as ChangesOpenTarget)
							}
						>
							<SelectTrigger id="changes-open-target" className="w-[180px]">
								<SelectValue />
							</SelectTrigger>
							<SelectContent>
								<SelectItem value="pane">
									<Trans>Pane in current tab</Trans>
								</SelectItem>
								<SelectItem value="tab">
									<Trans>New tab</Trans>
								</SelectItem>
							</SelectContent>
						</Select>
					</div>
				)}

				{showResourceMonitor && (
					<div className="flex items-center justify-between">
						<div className="space-y-0.5">
							<Label htmlFor="resource-monitor" className="text-sm font-medium">
								<HighlightText
									text={t({
										message: "Resource monitor",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>Show CPU and memory usage in the top bar</Trans>
							</p>
						</div>
						<Switch
							id="resource-monitor"
							checked={resourceMonitorEnabled ?? false}
							onCheckedChange={(enabled) =>
								setShowResourceMonitor.mutate({ enabled })
							}
							disabled={
								isResourceMonitorLoading || setShowResourceMonitor.isPending
							}
						/>
					</div>
				)}

				{showDictation && (
					<div className="flex items-center justify-between">
						<div className="space-y-0.5">
							<Label htmlFor="dictation" className="text-sm font-medium">
								<HighlightText
									text={t({
										message: "Dictation",
									})}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Show a microphone in the chat composer. Speech is transcribed
									by ChatGPT when Codex is signed in to it, otherwise on your
									Mac when possible, and otherwise by Organon's servers.
								</Trans>
							</p>
						</div>
						<Switch
							id="dictation"
							checked={dictationEnabled}
							onCheckedChange={(enabled) =>
								updateSetting("dictationEnabled", enabled)
							}
						/>
					</div>
				)}

				{showOrganonAnywhere && (
					<div className="flex items-center justify-between">
						<div className="space-y-0.5">
							<Label htmlFor="organon-anywhere" className="text-sm font-medium">
								<HighlightText
									text={t({ message: "Use Organon anywhere button" })}
									query={searchQuery}
								/>
							</Label>
							<p className="text-xs text-muted-foreground">
								<Trans>
									Show the sidebar button that links to Mobile, Cloud, the CLI
									and Self-hosted.
								</Trans>
							</p>
						</div>
						<Switch
							id="organon-anywhere"
							checked={organonAnywhereShown}
							onCheckedChange={(shown) =>
								updateSetting("showOrganonAnywhereButton", shown)
							}
						/>
					</div>
				)}

				{showStarGithub && <GithubStarRow searchQuery={searchQuery} />}
			</div>
		</div>
	);
}
