import { useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset } from "@organon/chat/core";
import { errorMessage } from "@organon/i18n/errors";
import type { WorkspaceStore } from "@organon/panes";
import { toast } from "@organon/ui/sonner";
import { useWorkspaceClient, workspaceTrpc } from "@organon/workspace-client";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import { useResolveAcpChatEnabled } from "renderer/hooks/useAcpChatEnabled";
import { useTerminalAppearance } from "renderer/hooks/useTerminalAppearance";
import {
	useV2AgentConfigs,
	v2AgentConfigsQueryOptions,
} from "renderer/hooks/useV2AgentConfigs";
import { readDefaultChatAgent } from "renderer/lib/default-chat-agent";
import { terminalQueryColors } from "renderer/lib/terminal/terminal-query-colors";
import type { StoreApi } from "zustand/vanilla";
import type {
	ChatPaneData,
	PaneViewerData,
	TerminalPaneData,
} from "../../types";
import { focusOrAddTerminalPane } from "../../utils/focusTerminalPane";
import { readLastChatAgent } from "../../utils/lastChatAgent";
import { useNewChatEntry } from "../useNewChatEntry";

export interface CreateNewAgentSessionInput {
	configId: string;
	/** The agent (Settings › Agents) the chat runs as. */
	agentProfileId?: string;
	placement: "split-pane" | "new-tab";
	prompt: string;
	forkSessionId?: string;
	attachments?: Array<{ attachmentId: string; name: string; mimeType: string }>;
	modelId?: string;
	modeId?: string;
}

export type CreateNewAgentSession = (
	input: CreateNewAgentSessionInput,
) => Promise<{ terminalId: string } | null>;

type OpenNewChat = () => Promise<{ terminalId: string } | null>;

export type OpenAgentChat = (
	input: Omit<CreateNewAgentSessionInput, "forkSessionId" | "prompt"> & {
		prompt?: string;
		presetId?: string;
		providerEntryKey?: string;
	},
) => Promise<{ terminalId: string } | null>;

interface UseAgentSessionLauncherOptions {
	workspaceId: string;
	store: StoreApi<WorkspaceStore<PaneViewerData>>;
}

export function useAgentSessionLauncher({
	workspaceId,
	store,
}: UseAgentSessionLauncherOptions): {
	createNewAgentSession: CreateNewAgentSession;
	openAgentChat: OpenAgentChat;
	openNewChat: OpenNewChat;
	focusAgentTerminal: (terminalId: string) => void;
} {
	const { t } = useLingui();
	const { mutateAsync: runAgent } = workspaceTrpc.agents.run.useMutation();
	const appearance = useTerminalAppearance();
	const resolveAcpChatEnabled = useResolveAcpChatEnabled();
	const { hostUrl } = useWorkspaceClient();
	const { data: agentConfigs } = useV2AgentConfigs(hostUrl);
	const queryClient = useQueryClient();
	const newChatEntry = useNewChatEntry(hostUrl);

	const openChatPane = useCallback<OpenAgentChat>(
		async (input) => {
			const configs = await queryClient
				.ensureQueryData(v2AgentConfigsQueryOptions(hostUrl))
				.catch(() => agentConfigs ?? []);
			const config =
				configs.find((entry) => entry.id === input.configId) ??
				configs.find((entry) => entry.presetId === input.presetId);
			const presetId = config?.presetId;
			if (!presetId || !acpHarnessForPreset(presetId)) return null;
			const state = store.getState();
			const terminalId = crypto.randomUUID();
			const label = config?.label;
			const pane = {
				kind: "chat-v3" as const,
				...(label ? { titleOverride: label } : {}),
				data: {
					terminalId,
					sessionId: null,
					agent: {
						id: presetId,
						...(input.configId && config?.id === input.configId
							? { configId: config.id }
							: {}),
					},
					...(input.prompt ? { pendingPrompt: input.prompt } : {}),
					...(input.attachments?.length
						? { pendingAttachments: input.attachments }
						: {}),
					...(input.providerEntryKey
						? { providerEntryKey: input.providerEntryKey }
						: {}),
					...(input.modelId ? { chatModelId: input.modelId } : {}),
					...(input.modeId ? { chatModeId: input.modeId } : {}),
					...(input.agentProfileId
						? { agentProfileId: input.agentProfileId }
						: {}),
				} satisfies ChatPaneData,
			};
			if (input.placement === "split-pane" && state.activeTabId) {
				state.addPane({ tabId: state.activeTabId, pane });
			} else {
				state.addTab({ panes: [pane] });
			}
			return { terminalId };
		},
		[queryClient, hostUrl, agentConfigs, store],
	);

	const openAgentChat = useCallback<OpenAgentChat>(
		async (input) =>
			(await resolveAcpChatEnabled()) ? openChatPane(input) : null,
		[resolveAcpChatEnabled, openChatPane],
	);

	const openNewChat = useCallback<OpenNewChat>(async () => {
		let entry: Awaited<ReturnType<typeof newChatEntry>>;
		try {
			entry = await newChatEntry(readDefaultChatAgent());
		} catch (error) {
			console.warn("[new-chat] could not set the login", error);
			toast.error(errorMessage(error, t({ message: "Unknown error" })));
			return null;
		}
		const launch = entry?.launch;
		if (entry && launch) {
			return openChatPane({
				configId: launch.configId ?? "",
				presetId: launch.presetId,
				providerEntryKey: entry.key,
				...(launch.model ? { modelId: launch.model } : {}),
				placement: "new-tab",
			});
		}
		const configs = await queryClient
			.ensureQueryData(v2AgentConfigsQueryOptions(hostUrl))
			.catch(() => agentConfigs ?? []);
		const chatPresetIds = configs
			.map((config) => config.presetId)
			.filter((presetId) => acpHarnessForPreset(presetId));
		const presetId = [
			readDefaultChatAgent(),
			readLastChatAgent(),
			"claude",
			...chatPresetIds,
		].find((candidate) => candidate && chatPresetIds.includes(candidate));
		if (!presetId) {
			toast.error(t({ message: "No installed agent can be opened as a chat" }));
			return null;
		}
		return openChatPane({ configId: "", presetId, placement: "new-tab" });
	}, [queryClient, hostUrl, agentConfigs, openChatPane, newChatEntry, t]);

	const createNewAgentSession = useCallback<CreateNewAgentSession>(
		async (input) => {
			if (!input.forkSessionId) {
				const chat = await openAgentChat(input);
				if (chat) return chat;
			}

			try {
				// Host pipeline bakes the prompt into the initialCommand using the
				// agent's argv/stdin transport — no follow-up writeInput needed,
				// no bind-wait race vs. the launching shell.
				const result = await runAgent({
					workspaceId,
					colors: terminalQueryColors(appearance.theme),
					agent: input.configId,
					prompt: input.prompt,
					...(input.attachments?.length
						? {
								attachmentIds: input.attachments.map(
									(attachment) => attachment.attachmentId,
								),
							}
						: {}),
					...(input.modelId ? { model: input.modelId } : {}),
					...(input.modeId ? { mode: input.modeId } : {}),
					...(input.forkSessionId
						? { forkSessionId: input.forkSessionId }
						: {}),
				});
				if (result.kind !== "terminal") {
					toast.error(
						t({
							message: "Selected agent isn't a terminal agent",
						}),
					);
					return null;
				}
				const terminalId = result.sessionId;
				const state = store.getState();
				const pane = {
					kind: "terminal" as const,
					titleOverride: result.label,
					data: { terminalId } as TerminalPaneData,
				};
				if (input.placement === "split-pane" && state.activeTabId) {
					state.addPane({ tabId: state.activeTabId, pane });
				} else {
					state.addTab({ panes: [pane] });
				}
				return { terminalId };
			} catch (error) {
				const description = errorMessage(
					error,
					t({
						message: "Unknown error",
					}),
				);
				toast.error(
					t({
						message: "Couldn't start agent session",
					}),
					{ description },
				);
				return null;
			}
		},
		[runAgent, store, workspaceId, t, appearance.theme, openAgentChat],
	);

	const focusAgentTerminal = useCallback(
		(terminalId: string) => {
			focusOrAddTerminalPane(store, terminalId);
		},
		[store],
	);

	return {
		createNewAgentSession,
		openAgentChat,
		openNewChat,
		focusAgentTerminal,
	};
}
