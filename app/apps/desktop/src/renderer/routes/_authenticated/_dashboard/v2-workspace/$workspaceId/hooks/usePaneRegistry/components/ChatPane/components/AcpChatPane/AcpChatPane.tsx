import { Trans, useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset, CONTINUE_PROMPT } from "@organon/chat/core";
import {
	AGENT_DEFAULT_MODE,
	type ChatMovedTo,
	type UserContent,
} from "@organon/chat/protocol";
import { errorMessage } from "@organon/i18n/errors";
import { getAgentModelSupport } from "@organon/shared/agent-models";
import { hostRemembersChatSelections } from "@organon/shared/host-version";
import {
	buildChatRewindPrompt,
	buildChatSessionHandoffPrompt,
} from "@organon/shared/session-handoff";
import { toast } from "@organon/ui/sonner";
import { useWorkspaceClient } from "@organon/workspace-client";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { TRPCClientError } from "@trpc/client";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useHostServiceInfo } from "renderer/hooks/host-service/useHostServiceInfo";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useTerminalAgentBindings } from "renderer/hooks/host-service/useTerminalAgentBindings";
import { useWorkspaceEvent } from "renderer/hooks/host-service/useWorkspaceEvent";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { readDefaultChatAgent } from "renderer/lib/default-chat-agent";
import { recordFeatureEvent } from "renderer/lib/feature-events";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useSetDefaultUsageAccount } from "renderer/routes/_authenticated/_dashboard/usage/hooks/useSetDefaultUsageAccount";
import { useAgentProfiles } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import { chatBackups } from "renderer/routes/_authenticated/utils/agentBackupOrder";
import {
	fallbackAccountKey,
	switchableAccounts,
} from "renderer/routes/_authenticated/utils/fallbackOrder";
import { isUnrestrictedMode } from "renderer/routes/_authenticated/utils/isUnrestrictedMode";
import {
	CUSTOM_PROVIDER_KEY,
	isCustomProviderKey,
	isNineRouterConfig,
	NINE_ROUTER_KEY,
	type ProviderLaunch,
} from "renderer/routes/_authenticated/utils/providerEntries";
import { useChatTurnSnapshotsEnabled } from "renderer/stores/chat-turn-snapshots";
import type { ChatMove, OpenFile } from "../../../../../../types";
import { isChatSessionReopened } from "../../../../../../utils/closedChatSessions";
import { saveLastChatAgent } from "../../../../../../utils/lastChatAgent";
import { useNewChatEntry } from "../../../../../useNewChatEntry";
import { useForkChatSession } from "../../../../hooks/useForkChatSession";
import {
	forgetSavedChatMode,
	freshStartMode,
	readSavedChatMode,
} from "../../../../utils/savedChatMode";
import type { AgentChoice } from "../../../ChatSession/components/Composer";
import { SessionView } from "../../../ChatSession/components/SessionView";
import { useSessionClient } from "../../../ChatSession/hooks/useSessionClient";
import type {
	OpenDiff,
	OpenLink,
} from "../../../ChatSession/providers/ChatPaneActionsProvider";
import type {
	ChatEditRequest,
	ChatForkTarget,
} from "../../../ChatSession/types";
import { carryReaderPosition } from "../../../ChatSession/utils/carriedReaderPosition";
import { useForkChat } from "../../hooks/useForkChat";
import { AcpRecovery } from "./components/AcpRecovery";
import { DraftChat } from "./components/DraftChat";
import { useChatSessionLiveness } from "./hooks/useChatSessionLiveness";
import { useReplacementSession } from "./hooks/useReplacementSession";
import { acceptedProviderMove } from "./utils/acceptedProviderMove/acceptedProviderMove";
import {
	closeChatForAccountSwitch,
	closeChatForProviderSwitch,
} from "./utils/closeChatForAccountSwitch";
import { createWhenReachable } from "./utils/createWhenReachable";
import { leftFallbackKeys, markFallbackLeft } from "./utils/leftFallbackKeys";
import {
	currentChatAccountKey,
	currentFallbackKey,
	nextFallbackProvider,
} from "./utils/nextFallbackProvider";
import {
	type SessionInfo,
	sessionInfoFromState,
} from "./utils/sessionInfoFromState";
import {
	isChatCreateWatched,
	sharedChatCreate,
	watchChatCreate,
} from "./utils/sharedChatCreate";
import { switchableChatPresets } from "./utils/switchableChatPresets";
import { preflightProviderSwitch } from "./utils/switchableChatPresets/preflightProviderSwitch";
import { warmTranscript } from "./utils/warmTranscript";

/**
 * A chat bridged to an agent session, resumed by its session id. `agent` comes
 * from the pane: the terminal it may have come from is stopped.
 */
const MAX_RECOVERIES = 3;
const REPLACEMENT_TIMEOUT_MS = 30_000;

export interface AgentSwitchTarget {
	providerEntryKey?: string;
	presetId: string;
	/** The agent config the new chat runs under; absent for the agent's default. */
	configId?: string;
	label: string;
	model: { id: string; label: string } | null;
	modeId: string | undefined;
	handoffPrompt: string | null;
	/** The provider the pane leaves, named on the new chat's first message. */
	fromLabel?: string;
	/** Set when the switch was automatic, after the old provider's usage limit. */
	reason?: "usage_limit";
	/** Prompts the old chat still had queued; sent after the handoff. */
	queued?: UserContent[][];
}

export function AcpChatPane({
	agent,
	providerEntryKey,
	onProviderEntryChange,
	draftId,
	isActive,
	onSessionInfo,
	onPendingPromptsSent,
	onLaunchPromptDelivered,
	onQueuePrompt,
	onOpenDiff,
	onRestoreQueuedPrompts,
	onOpenFile,
	onOpenLink,
	getOpenFilePaths,
	onOpenHistory,
	onNewChat,
	onModeChange,
	onSessionCreated,
	onSwitchAgent,
	onMoved,
	onMovedByHost,
	onOpenAgentChat,
	onOpenForkedChat,
	onRewound,
	pendingPrompts,
	launchPrompt,
	sessionId,
	terminalId,
	workspaceId,
	modelId,
	effortId,
	modeId,
	agentProfileId,
}: {
	workspaceId: string;
	terminalId: string;
	draftId?: string;
	providerEntryKey?: string;
	onProviderEntryChange?: (key: string) => void;
	/** `sessionId` is absent until the agent has run a turn to report one. */
	agent: { id: string; sessionId?: string; configId?: string } | undefined;
	isActive: boolean;
	sessionId: string | null;
	pendingPrompts: UserContent[][];
	/** A cloud launch's first prompt, which the agent got before this pane. */
	launchPrompt?: string;
	onPendingPromptsSent: () => void;
	onLaunchPromptDelivered?: () => void;
	onQueuePrompt: (content: UserContent[]) => void;
	onRestoreQueuedPrompts: (prompts: UserContent[][]) => void;
	onSessionCreated: (sessionId: string, pendingPrompt?: string) => void;
	onModeChange?: (modeId: string) => void;
	onSessionInfo: (info: SessionInfo) => void;
	onOpenFile?: OpenFile;
	onOpenDiff?: OpenDiff;
	onOpenLink?: OpenLink;
	getOpenFilePaths?: () => ReadonlySet<string>;
	/** Opens the pane header's chat history picker, as `/resume` does. */
	onOpenHistory?: () => void;
	/** Opens a fresh chat, titled with its label: on `launch` when given, else this pane's agent. */
	onNewChat?: (label: string | undefined, launch?: ProviderLaunch) => void;
	onSwitchAgent?: (target: AgentSwitchTarget) => void;
	/** Called after each move to another provider or login, to show it in the chat. */
	onMoved?: (move: ChatMove) => void;
	/** Called once when the host moved this chat's work to another chat. */
	onMovedByHost?: (to: ChatMovedTo, move: ChatMove) => void;
	onOpenAgentChat?: (target: AgentSwitchTarget) => void;
	onOpenForkedChat?: (fork: { sessionId: string; terminalId: string }) => void;
	onRewound?: (prompt: string) => void;
	modelId?: string;
	effortId?: string;
	modeId?: string;
	/** The agent the chat was opened for; its backup models replace the provider list's order. */
	agentProfileId?: string;
}) {
	const { t } = useLingui();
	const snapshotWorktree = useChatTurnSnapshotsEnabled();
	const { client, wiring } = useSessionClient(sessionId);
	const forkChatSession = useForkChatSession(workspaceId);
	const { forkToWorktree, canForkToWorktree } = useForkChat(workspaceId);
	const { hostUrl } = useWorkspaceClient();
	const hostInfo = useHostServiceInfo(hostUrl);
	const { data: agentConfigs } = useV2AgentConfigs(hostUrl);
	// A config edited since to run another agent no longer applies to this chat.
	const agentLabel = (
		agentConfigs?.find(
			(config) =>
				config.id === agent?.configId && config.presetId === agent?.id,
		) ?? agentConfigs?.find((config) => config.id === agent?.id)
	)?.label;
	const harness = acpHarnessForPreset(agent?.id);
	const [failure, setFailure] = useState<string | null>(null);
	const [failedResume, setFailedResume] = useState(false);
	const [switchingAccount, setSwitchingAccount] = useState(false);
	const [transferredFrom, setTransferredFrom] = useState<string | null>(null);
	const {
		replacement,
		hold: holdReplacement,
		release: releaseReplacement,
	} = useReplacementSession((orphan) => {
		void wiring.transport
			.closeSession({ sessionId: orphan })
			.catch(() => undefined);
	});

	const { stored, checking } = useChatSessionLiveness({
		hostUrl,
		sessionId,
		transport: wiring.transport,
	});
	const queryClient = useQueryClient();
	useWorkspaceEvent(
		"chat:sessions-changed",
		workspaceId,
		() => {
			void queryClient.invalidateQueries({
				queryKey: ["acp-chat-session", sessionId],
			});
			void queryClient.invalidateQueries({
				queryKey: ["acp-chat-replacement"],
			});
		},
		sessionId !== null,
	);

	// A pane opened onto a running chat, such as from the CLI, learns whose chat it is: a restart
	// or a switch from it must keep the agent's rules.
	const runsAs = stored?.live ? stored.session?.agentProfileId : undefined;
	useEffect(() => {
		if (runsAs && !agentProfileId) onSessionInfo({ agentProfileId: runsAs });
	}, [runsAs, agentProfileId, onSessionInfo]);

	const createKey = `${terminalId}:${agent?.id ?? ""}:${agentProfileId ?? ""}`;
	useEffect(() => watchChatCreate(createKey), [createKey]);
	const attaching = useRef(false);
	const recoveryInFlight = useRef(false);
	const closedSwitch = useRef<{
		sessionId: string;
		queued: UserContent[][];
	} | null>(null);
	// A switch to another agent remounts this pane; its pending calls must not
	// write the old agent back over the new one.
	const mounted = useRef(true);
	useEffect(() => {
		mounted.current = true;
		return () => {
			mounted.current = false;
		};
	}, []);
	const start = useCallback(
		async (
			resumeHarness: string,
			resume?: string,
			replacing = false,
			model?: string,
			defaultAccount = false,
		): Promise<boolean> => {
			attaching.current = true;
			setFailure(null);
			try {
				const savedModeId =
					resume || !agent ? undefined : readSavedChatMode(agent.id);
				const startModeId = resume
					? modeId
					: freshStartMode(modeId, savedModeId);
				const commandId = crypto.randomUUID();
				const startModelId = model ?? modelId;
				const createdId = await sharedChatCreate(
					createKey,
					() =>
						createWhenReachable({
							attempt: () =>
								wiring.transport
									.createSession({
										commandId,
										workspaceId,
										harness: resumeHarness,
										terminalId,
										...(agentProfileId ? { agentProfileId } : {}),
										...(startModelId ? { modelId: startModelId } : {}),
										...(effortId ? { effortId } : {}),
										...(startModeId ? { modeId: startModeId } : {}),
										// A resumed chat keeps the config it ran under.
										...(!resume && agent?.configId
											? { agentConfigId: agent.configId }
											: {}),
										...(resume ? {} : { rememberSelections: true }),
										...(resume
											? {
													resume: {
														harnessSessionId: resume,
														...(replacing && sessionId
															? { replacesSessionId: sessionId }
															: {}),
														...(defaultAccount ? { defaultAccount } : {}),
													},
												}
											: {}),
									})
									.then((created) => created.sessionId),
							isReachableFailure: (error) =>
								error instanceof TRPCClientError && error.data != null,
							shouldContinue: () => isChatCreateWatched(createKey),
						}),
					(orphan) => {
						void wiring.transport
							.closeSession({ sessionId: orphan })
							.catch(() => undefined);
					},
				);
				if (
					agent &&
					savedModeId &&
					startModeId === savedModeId &&
					hostRemembersChatSelections(hostInfo.data?.version)
				) {
					forgetSavedChatMode(agent.id);
				}
				if (!mounted.current) return false;
				if (replacing) holdReplacement(createdId);
				else onSessionCreated(createdId);
				return true;
			} catch (error) {
				attaching.current = false;
				if (replacing) recoveryInFlight.current = false;
				setFailedResume(Boolean(resume));
				setFailure(error instanceof Error ? error.message : String(error));
				return false;
			}
		},
		[
			createKey,
			agentProfileId,
			wiring.transport,
			workspaceId,
			terminalId,
			onSessionCreated,
			holdReplacement,
			modelId,
			effortId,
			modeId,
			agent,
			sessionId,
			hostInfo.data?.version,
		],
	);

	// A pane adopted in the background never saw the stream report the agent
	// session, so recovery takes it from the host's row instead.
	const agentSessionId =
		agent?.sessionId ?? stored?.session?.harnessSessionId ?? undefined;
	// Resuming when there is a session to resume, and a plain new one when the
	// pane was opened straight onto the chat and no agent has run yet.
	useEffect(() => {
		if (sessionId || attaching.current || !harness) return;
		void start(harness, agentSessionId);
	}, [sessionId, harness, agentSessionId, start]);

	// The agent copies the session whole — `session/fork` takes no truncation
	// point — so where it was clicked from makes no difference to the branch.
	const forkHere = useCallback(() => {
		if (!sessionId) return;
		void forkChatSession(sessionId).then((forked) => {
			if (!forked) return;
			if (!mounted.current || !onOpenForkedChat) {
				void wiring.transport
					.closeSession({ sessionId: forked.sessionId })
					.catch(() => undefined);
				return;
			}
			onOpenForkedChat(forked);
		});
	}, [forkChatSession, wiring.transport, sessionId, onOpenForkedChat]);

	// A worktree of its own cannot resume this session — the agent keys its
	// sessions to a project directory — so that branch is a fresh chat handed
	// the conversation. Both live under one control because the user is
	// choosing where the work continues, not which mechanism carries it.
	const fork = useCallback(
		(target: ChatForkTarget, transcript: string) => {
			if (target === "workspace") {
				forkHere();
				return;
			}
			if (!agent) return;
			void forkToWorktree({
				agentId: agent.configId ?? agent.id,
				agentLabel: agentLabel ?? agent.id,
				agentProfileId,
				transcript,
			});
		},
		[forkHere, forkToWorktree, agent, agentLabel, agentProfileId],
	);

	const presetLabel =
		agentLabel ??
		agentConfigs?.find((config) => config.presetId === agent?.id)?.label;
	const newChatEntry = useNewChatEntry(hostUrl);
	const newChat = useMemo(
		() =>
			onNewChat
				? () =>
						void newChatEntry(readDefaultChatAgent())
							.then((entry) =>
								entry?.launch
									? onNewChat(entry.label, {
											...entry.launch,
											providerEntryKey: entry.key,
										})
									: onNewChat(presetLabel),
							)
							.catch((error: unknown) => {
								console.warn("[new-chat] could not set the login", error);
								toast.error(
									errorMessage(error, t({ message: "Unknown error" })),
								);
							})
				: undefined,
		[onNewChat, presetLabel, newChatEntry, t],
	);

	const startFresh = useCallback(() => {
		if (!harness) return;
		attaching.current = false;
		void start(harness);
	}, [harness, start]);

	const continueInNewChat = useMemo(
		() =>
			agent && onOpenAgentChat
				? (handoff: string) =>
						onOpenAgentChat({
							presetId: agent.id,
							...(agent.configId ? { configId: agent.configId } : {}),
							...(providerEntryKey ? { providerEntryKey } : {}),
							label: agentLabel ?? agent.id,
							model: modelId
								? {
										id: modelId,
										label:
											getAgentModelSupport(agent.id)?.models.find(
												(model) => model.id === modelId,
											)?.label ?? modelId,
									}
								: null,
							modeId,
							handoffPrompt: buildChatSessionHandoffPrompt({
								transcript: handoff,
								...(agentLabel ? { sourceAgentLabel: agentLabel } : {}),
							}),
						})
				: undefined,
		[agent, onOpenAgentChat, agentLabel, modelId, modeId, providerEntryKey],
	);

	const startNewChat = useCallback(async () => {
		if (!harness) return false;
		const previous = sessionId;
		attaching.current = false;
		const started = await start(harness);
		if (started && previous) {
			void wiring.transport
				.closeSession({ sessionId: previous })
				.catch((error: unknown) =>
					console.warn("[acp-chat] could not close the earlier chat", error),
				);
		}
		return started;
	}, [harness, sessionId, start, wiring.transport]);

	const { data: installedPresetIds } = useQuery({
		queryKey: ["chat-installed-agents", hostUrl],
		queryFn: async () =>
			(
				await getHostServiceClientByUrl(
					hostUrl,
				).sessions.installedAgents.query()
			).presetIds,
		enabled: !!hostUrl,
		staleTime: 60_000,
		refetchOnWindowFocus: "always",
		retry: false,
	});

	const agents = useAgentProfiles(hostUrl).list.data?.agents;
	const {
		own: agentOrder,
		base: baseOrder,
		asks,
	} = useMemo(
		() => chatBackups(agents, agentProfileId),
		[agents, agentProfileId],
	);
	// The Rust host moves its own chats, so here they only offer the move.
	const askFirst = asks || sessionId?.startsWith("rust:") === true;
	const { enabled: fallbackEnabled, entries: providerList } =
		useProviderEntries(hostUrl, agentOrder, baseOrder);
	const { data: usageQuota } = useHostUsageQuota(hostUrl);
	const setDefaultAccount = useSetDefaultUsageAccount(hostUrl).mutateAsync;
	const bindings = useTerminalAgentBindings(workspaceId);
	const binding = bindings.get(terminalId);
	const sessionAccount =
		binding?.chatSessionId === sessionId ? binding.account : undefined;
	const continueAfterRestart = useRef<string | null>(null);
	const switchAccount = useCallback(
		async (
			setAccount: () => Promise<unknown>,
			reason?: "usage_limit",
			model?: string,
			onAccepted?: () => void,
		) => {
			if (!harness || !sessionId || recoveryInFlight.current) return false;
			recoveryInFlight.current = true;
			setSwitchingAccount(true);
			try {
				const queued = await closeChatForAccountSwitch({
					transport: wiring.transport,
					sessionId,
					setAccount,
					onClosed: onRestoreQueuedPrompts,
					closed: closedSwitch,
				});
				recordFeatureEvent("account_switch", {
					agent: agent?.id ?? null,
					reason: reason ?? "manual",
					sessionId,
				});
				if (!mounted.current) return false;
				// As the runtime resumes after a limit: the queue first, else a plain continue.
				if (reason === "usage_limit" && queued.length === 0) {
					continueAfterRestart.current = CONTINUE_PROMPT;
				}
				setTransferredFrom(sessionId);
				const restarted = await start(
					harness,
					agentSessionId,
					true,
					model,
					true,
				);
				if (!restarted) continueAfterRestart.current = null;
				if (!restarted && mounted.current) setTransferredFrom(null);
				return acceptedProviderMove(restarted, () => onAccepted?.());
			} catch (error) {
				recoveryInFlight.current = false;
				console.error("[acp-chat] account switch failed", error);
				toast.error(t({ message: "Couldn't stop the chat" }));
				return false;
			} finally {
				if (mounted.current) setSwitchingAccount(false);
			}
		},
		[
			harness,
			sessionId,
			wiring.transport,
			onRestoreQueuedPrompts,
			start,
			agentSessionId,
			agent?.id,
			t,
		],
	);
	// A config with its own env (9Router's address, another account) is named
	// next to the model, since its icon and models are its agent's.
	const viaConfig = agentConfigs?.find(
		(config) =>
			config.id === agent?.configId &&
			config.presetId === agent?.id &&
			Object.keys(config.env).length > 0,
	)?.label;
	// Bumped when a chat leaves a fallback key, so the memo below offers the next one.
	const [leftVersion, setLeftVersion] = useState(0);
	// biome-ignore lint/correctness/useExhaustiveDependencies: leftVersion reruns the memo when the left-key map changes
	const agentSwitch = useMemo(() => {
		if (!agent || !onSwitchAgent) return undefined;
		const presetIds = switchableChatPresets(
			[
				...new Set((agentConfigs ?? []).map((config) => config.presetId)),
			].filter((presetId) => acpHarnessForPreset(presetId)),
			installedPresetIds,
			agent.id,
		);
		if (!presetIds.includes(agent.id)) return undefined;
		const nineRouter = presetIds.includes("claude")
			? agentConfigs?.find(isNineRouterConfig)
			: undefined;
		const onNineRouter =
			nineRouter !== undefined && agent.configId === nineRouter.id;
		const customKey = agent.configId
			? `${CUSTOM_PROVIDER_KEY}:${agent.configId}`
			: undefined;
		const onCustom =
			customKey !== undefined &&
			providerList.some((entry) => entry.key === customKey);
		const labelOf = (presetId: string) =>
			agentConfigs?.find(
				(config) =>
					config.presetId === presetId &&
					config.id !== nineRouter?.id &&
					!isCustomProvider(config),
			)?.label ?? presetId;
		const modelsOf = (presetId: string) =>
			(getAgentModelSupport(presetId)?.models ?? []).map(({ id, label }) => ({
				id,
				label,
			}));
		const accounts = switchableAccounts(usageQuota ?? []).filter((account) =>
			presetIds.includes(account.agent),
		);
		// A config with its own env runs outside the host's default login.
		const ownAccounts = viaConfig
			? []
			: accounts.filter((account) => account.agent === agent.id);
		const currentAccountKey = viaConfig
			? undefined
			: currentChatAccountKey(agent.id, sessionAccount, providerEntryKey);
		const currentAccount = ownAccounts.find(
			(account) => fallbackAccountKey(account) === currentAccountKey,
		);
		const accountName = (account: (typeof accounts)[number]) =>
			account.email ?? account.sourceLabel;
		// An entry this chat cannot run keeps its place, so the chat still knows where it stands.
		const entries = providerList.map((entry) =>
			entry.launch &&
			presetIds.includes(entry.launch.presetId) &&
			(!entry.launch.configId ||
				entry.launch.configId === nineRouter?.id ||
				isCustomProviderKey(entry.key))
				? entry
				: { ...entry, launch: null },
		);
		const keys = entries.map((entry) => entry.key);
		const currentKey = currentFallbackKey(
			keys,
			onNineRouter
				? NINE_ROUTER_KEY
				: onCustom && customKey
					? customKey
					: agent.id,
			onNineRouter
				? modelId
					? `${NINE_ROUTER_KEY}:${modelId}`
					: undefined
				: currentAccountKey,
			providerEntryKey,
		);
		const fromLabel =
			entries.find((entry) => entry.key === currentKey)?.label ??
			presetLabel ??
			agent.id;
		const fallback = fallbackEnabled
			? nextFallbackProvider(
					entries.filter((entry) => !isCustomProviderKey(entry.key)),
					currentKey,
					currentAccountKey,
					leftFallbackKeys(terminalId),
					agentOrder !== null,
				)
			: null;
		// The tabs are the provider list's entries, in its order.
		const tabs: (AgentChoice & { key: string })[] = entries.flatMap(
			({ key, label, iconId, launch }) => {
				if (!launch) return [];
				const login = accounts.find(
					(account) => fallbackAccountKey(account) === launch.account,
				);
				const tabLabel = launch.configId
					? launch.configId === nineRouter?.id
						? nineRouter?.label
						: undefined
					: login
						? (login.email?.split("@")[0] ?? login.sourceLabel)
						: undefined;
				return [
					{
						key,
						presetId: launch.presetId,
						...(launch.configId ? { configId: launch.configId } : {}),
						iconId,
						label,
						...(tabLabel ? { tabLabel } : {}),
						// A custom endpoint serves its own models, never Claude's.
						models: launch.model
							? [{ id: launch.model, label: launch.model }]
							: isCustomProviderKey(key)
								? []
								: modelsOf(launch.presetId),
					},
				];
			},
		);
		// Agents the list does not name keep a tab, after it.
		for (const presetId of presetIds) {
			if (!tabs.some((tab) => tab.presetId === presetId && !tab.configId)) {
				tabs.push({
					key: presetId,
					presetId,
					label: labelOf(presetId),
					models: modelsOf(presetId),
				});
			}
		}
		if (nineRouter && !tabs.some((tab) => tab.configId === nineRouter.id)) {
			tabs.push({
				key: NINE_ROUTER_KEY,
				presetId: "claude",
				configId: nineRouter.id,
				label: nineRouter.label,
				models: modelsOf("claude"),
			});
		}
		const moveToLogin = (
			account: (typeof accounts)[number],
			reason?: "usage_limit",
			model?: string,
		) => {
			const provider = account.agent;
			if (provider !== "claude" && provider !== "codex") return false;
			const to =
				entries.find((entry) => entry.key === fallbackAccountKey(account))
					?.label ?? `${labelOf(provider)} · ${accountName(account)}`;
			return switchAccount(
				async () => {
					await setDefaultAccount({
						agent: provider,
						selection: account.selection,
					});
				},
				reason,
				model,
				() => {
					if (reason === "usage_limit") {
						markFallbackLeft(terminalId, currentKey);
						setLeftVersion((version) => version + 1);
					}
					onProviderEntryChange?.(fallbackAccountKey(account));
					onMoved?.({ to, from: fromLabel, ...(reason ? { reason } : {}) });
				},
			);
		};
		const loginTabs = tabs.some(
			(tab) => !tab.configId && tab.key.startsWith(`${agent.id}:`),
		);
		return {
			currentPresetId: agent.id,
			...(onNineRouter ? { currentConfigId: nineRouter.id } : {}),
			...(onCustom ? { currentConfigId: agent.configId } : {}),
			currentKey,
			...(fallback?.launch
				? {
						fallback: {
							key: fallback.key,
							presetId: fallback.launch.presetId,
							label: fallback.label,
							...(askFirst ? { askFirst } : {}),
						},
					}
				: {}),
			...(viaConfig ? { via: viaConfig } : {}),
			agents: tabs,
			// The logins are tabs when the list names them; else they are listed here.
			...(ownAccounts.length > 1 && !loginTabs
				? {
						accounts: ownAccounts.map((account) => ({
							key: fallbackAccountKey(account),
							label: accountName(account),
							plan: account.plan,
							current: account === currentAccount,
						})),
						onSwitchAccount: (key: string) => {
							const account = ownAccounts.find(
								(entry) => fallbackAccountKey(entry) === key,
							);
							if (account) moveToLogin(account);
						},
					}
				: {}),
			onSwitch: async (
				presetId: string,
				nextModel: { id: string; label: string } | null,
				transcript: string,
				currentModeId: string | undefined,
				options?: {
					configId?: string;
					key?: string;
					reason?: "usage_limit";
					queued?: UserContent[][];
				},
			) => {
				const entry = entries.find(
					(candidate) => candidate.key === options?.key,
				);
				const launch = entry?.launch ?? undefined;
				const configId = options?.configId ?? launch?.configId;
				const model =
					nextModel ??
					(launch?.model ? { id: launch.model, label: launch.model } : null);
				// Another login of the chat's own provider resumes the same chat on it.
				const ownLogin = configId
					? undefined
					: ownAccounts.find(
							(account) => fallbackAccountKey(account) === launch?.account,
						);
				if (ownLogin) {
					return moveToLogin(ownLogin, options?.reason, model?.id);
				}
				// One switch at a time: an automatic move and a click must not both run.
				if (recoveryInFlight.current) return false;
				recoveryInFlight.current = true;
				try {
					const label = configId
						? (agentConfigs?.find((config) => config.id === configId)?.label ??
							presetId)
						: labelOf(presetId);
					const currentLabel = presetLabel ?? agent.id;
					const target: AgentSwitchTarget = {
						presetId,
						...(options?.key ? { providerEntryKey: options.key } : {}),
						...(configId ? { configId } : {}),
						...(options?.reason ? { reason: options.reason } : {}),
						...(options?.queued?.length ? { queued: options.queued } : {}),
						label,
						model,
						// Never more access than the chat being left.
						modeId: isUnrestrictedMode(currentModeId)
							? undefined
							: AGENT_DEFAULT_MODE,
						handoffPrompt: transcript.trim()
							? buildChatSessionHandoffPrompt({
									transcript,
									sourceAgentLabel: currentLabel,
								})
							: null,
						fromLabel: currentLabel,
					};
					const nextAccount = accounts.find(
						(account) => fallbackAccountKey(account) === launch?.account,
					);
					try {
						await preflightProviderSwitch(presetId, agent.id, async () => {
							if (!hostUrl) throw new Error("Host unavailable");
							return getHostServiceClientByUrl(
								hostUrl,
							).sessions.installedAgents.query();
						});
						if (!mounted.current) return false;
						target.queued = await closeChatForProviderSwitch({
							transport: wiring.transport,
							sessionId,
							queued: options?.queued,
							closed: closedSwitch,
							onClosed: onRestoreQueuedPrompts,
							setAccount: async () => {
								if (
									nextAccount &&
									(nextAccount.agent === "claude" ||
										nextAccount.agent === "codex")
								) {
									await setDefaultAccount({
										agent: nextAccount.agent,
										selection: nextAccount.selection,
									});
								}
							},
						});
					} catch (error) {
						console.warn("[acp-chat] provider switch failed", error);
						toast.error(errorMessage(error, t({ message: "Unknown error" })));
						return false;
					}
					if (!mounted.current) return false;
					recordFeatureEvent("agent_switch", {
						from: agent.id,
						to: presetId,
						toConfig: configId ?? null,
						fromKey: currentKey,
						toKey: options?.key ?? null,
						reason: options?.reason ?? "manual",
						sessionId: sessionId ?? null,
						handoffChars: transcript.trim().length,
					});
					if (options?.reason === "usage_limit") {
						markFallbackLeft(terminalId, currentKey);
						setLeftVersion((version) => version + 1);
					}
					// A move within one agent does not remount the pane, so it starts the next chat here.
					attaching.current = false;
					onSwitchAgent(target);
					onMoved?.({
						to: entry?.label ?? label,
						from: fromLabel,
						...(options?.reason ? { reason: options.reason } : {}),
					});
					return true;
				} finally {
					recoveryInFlight.current = false;
				}
			},
		};
	}, [
		agent,
		agentConfigs,
		agentOrder,
		askFirst,
		fallbackEnabled,
		hostUrl,
		installedPresetIds,
		leftVersion,
		modelId,
		onMoved,
		presetLabel,
		providerList,
		providerEntryKey,
		onProviderEntryChange,
		onRestoreQueuedPrompts,
		viaConfig,
		onSwitchAgent,
		usageQuota,
		sessionAccount,
		sessionId,
		setDefaultAccount,
		switchAccount,
		t,
		terminalId,
		wiring.transport,
	]);

	const followed = useRef<string | null>(null);
	const follow = (to: ChatMovedTo) => {
		if (!onMovedByHost || followed.current === to.sessionId) return;
		followed.current = to.sessionId;
		// The person is moving this chat elsewhere, so the host's chat must not work on beside it.
		if (recoveryInFlight.current) {
			void wiring.transport
				.closeSession({ sessionId: to.sessionId })
				.catch(() => undefined);
			return;
		}
		const labelOf = (key: string) => {
			const provider = key.split(":")[0] ?? key;
			return (
				providerList.find((entry) => entry.key === key)?.label ??
				// A custom provider's key is its config's id.
				agentConfigs?.find(
					(config) => config.id === key || config.presetId === provider,
				)?.label ??
				provider
			);
		};
		if (sessionId && to.keepsHistory) {
			carryReaderPosition(sessionId, to.sessionId);
		}
		onMovedByHost(to, {
			to: labelOf(to.key),
			from: labelOf(to.from),
			...(to.reason ? { reason: to.reason } : {}),
		});
	};
	const movedTo = stored?.movedTo;
	// biome-ignore lint/correctness/useExhaustiveDependencies: one move is followed once
	useEffect(() => {
		if (movedTo) follow(movedTo);
	}, [movedTo]);

	const sessionDead = stored?.session?.status === "dead";
	const sessionStopped =
		stored !== undefined && stored !== null && !stored.live;
	// A stopped or dead chat has not lost anything: the agent session it was
	// bound to can be loaded again. Dead means the agent exited or failed to
	// start, and a later attempt may get past either. Reopening a pane should
	// just work, so do it.
	const continuedInTerminal =
		agentSessionId !== undefined &&
		[...bindings.values()].some(
			(binding) =>
				binding.agentSessionId === agentSessionId &&
				!binding.chatSessionId &&
				binding.endedAt === undefined,
		);
	const closedElsewhere =
		stored?.session?.closedByUser === true &&
		!!sessionId &&
		!isChatSessionReopened(sessionId);
	const recoverable = Boolean(
		(sessionStopped || sessionDead) &&
			harness &&
			!movedTo &&
			!continuedInTerminal &&
			!closedElsewhere,
	);
	const recoveries = useRef(0);
	if (stored?.live && !sessionDead) recoveries.current = 0;
	const recover = useCallback(() => {
		if (!harness || !sessionId || recoveryInFlight.current) return;
		recoveryInFlight.current = true;
		void wiring.transport
			.closeSession({ sessionId })
			.catch(() => undefined)
			.then(() => start(harness, agentSessionId, true));
	}, [harness, agentSessionId, sessionId, start, wiring.transport]);
	useEffect(() => {
		if (continuedInTerminal) continueAfterRestart.current = null;
	}, [continuedInTerminal]);
	const restartAndContinue = useCallback(
		async (prompt: string) => {
			if (!sessionId) return false;
			continueAfterRestart.current = prompt;
			try {
				await wiring.transport.closeSession({ sessionId });
				return true;
			} catch (error) {
				continueAfterRestart.current = null;
				console.warn("[acp-chat] could not restart the agent", error);
				toast.error(t({ message: "Couldn't stop the chat" }));
				return false;
			}
		},
		[sessionId, wiring.transport, t],
	);
	const { data: replacementState } = useQuery({
		enabled: replacement !== null,
		queryKey: ["acp-chat-replacement", replacement],
		queryFn: () =>
			replacement
				? wiring.transport.getSession({ sessionId: replacement })
				: Promise.resolve(null),
		refetchInterval: 500,
		refetchIntervalInBackground: true,
	});
	const warmed = useRef<{ sessionId: string; done: Promise<void> } | null>(
		null,
	);
	useEffect(() => {
		if (!replacement) return;
		const commit = () => {
			recoveryInFlight.current = false;
			const prompt = continueAfterRestart.current ?? undefined;
			continueAfterRestart.current = null;
			if (sessionId) carryReaderPosition(sessionId, replacement);
			onSessionCreated(replacement, prompt);
			releaseReplacement();
		};
		const status = replacementState?.session?.status;
		if (status === "dead") {
			recoveryInFlight.current = false;
			continueAfterRestart.current = null;
			releaseReplacement();
			setFailure(
				replacementState?.lastError ??
					t({ message: "The agent stopped while resuming the conversation." }),
			);
			return;
		}
		if (replacementState?.live && status !== "starting") {
			if (warmed.current?.sessionId !== replacement) {
				warmed.current = {
					sessionId: replacement,
					done: warmTranscript(replacement, wiring).catch(() => undefined),
				};
			}
			let current = true;
			void warmed.current.done.then(() => {
				if (current) commit();
			});
			return () => {
				current = false;
			};
		}
		const timer = setTimeout(commit, REPLACEMENT_TIMEOUT_MS);
		return () => clearTimeout(timer);
	}, [
		replacement,
		replacementState,
		sessionId,
		wiring,
		onSessionCreated,
		releaseReplacement,
		t,
	]);
	const recovering =
		switchingAccount ||
		replacement !== null ||
		(recoverable && recoveries.current < MAX_RECOVERIES);
	useEffect(() => {
		if (!recovering || recoveryInFlight.current) return;
		const delayMs =
			recoveries.current === 0 && failure === null
				? 0
				: 1_000 * 2 ** Math.max(recoveries.current - 1, 0);
		const timer = setTimeout(() => {
			recoveries.current += 1;
			recover();
		}, delayMs);
		return () => clearTimeout(timer);
	}, [recovering, recover, failure]);
	const retryRecovery = useCallback(() => {
		recoveries.current = 0;
		setFailure(null);
		recover();
	}, [recover]);

	const draftKey = `chat-v3-draft:${draftId ?? terminalId}`;

	const editMessage = useCallback(
		async (request: ChatEditRequest) => {
			if (!sessionId || !onRewound) return;
			const handoffPrompt = request.transcript.trim()
				? buildChatRewindPrompt({
						transcript: request.transcript,
						...(agentLabel ? { sourceAgentLabel: agentLabel } : {}),
					})
				: null;
			let rewound: { sessionId: string } | null;
			try {
				rewound = await wiring.transport.rewindSession({
					commandId: crypto.randomUUID(),
					sessionId,
					itemId: request.itemId,
					workspaceId,
					prompt: request.messageText,
					...(handoffPrompt ? { handoffPrompt } : {}),
					...(modelId ? { modelId } : {}),
					...(effortId ? { effortId } : {}),
					...(modeId ? { modeId } : {}),
					...(snapshotWorktree ? { snapshotWorktree: true } : {}),
				});
			} catch (error) {
				// A host from before rewindSession: fall back to a fresh session
				// that is handed the conversation in plain view.
				if (
					!(
						error instanceof TRPCClientError &&
						/No procedure/.test(error.message)
					)
				) {
					console.error("[acp-chat] edit failed", error);
					toast.error(t({ message: "Couldn't edit the message" }), {
						description: errorMessage(error, t({ message: "Unknown error" })),
					});
					return;
				}
				rewound = null;
			}
			if (!mounted.current) return;
			if (rewound) {
				onSessionCreated(rewound.sessionId);
			} else {
				attaching.current = false;
				onRewound(
					handoffPrompt
						? `${handoffPrompt}\n\n${request.messageText}`
						: request.messageText,
				);
			}
			void wiring.transport
				.closeSession({ sessionId })
				.catch((error: unknown) =>
					console.warn("[acp-chat] could not close the edited chat", error),
				);
		},
		[
			sessionId,
			onRewound,
			onSessionCreated,
			wiring.transport,
			workspaceId,
			t,
			agentLabel,
			modelId,
			effortId,
			modeId,
			snapshotWorktree,
		],
	);
	const onEditMessage = useCallback(
		(request: ChatEditRequest) => void editMessage(request),
		[editMessage],
	);

	const launched = useMemo(
		() =>
			launchPrompt
				? [{ type: "text" as const, text: launchPrompt }]
				: undefined,
		[launchPrompt],
	);
	const draft = () => (
		<DraftChat
			draftKey={draftKey}
			getOpenFilePaths={getOpenFilePaths}
			isActive={isActive}
			launched={launched}
			onOpenHistory={onOpenHistory}
			onQueue={onQueuePrompt}
			queued={pendingPrompts}
			workspaceId={workspaceId}
		/>
	);

	const lost = failure !== null && stored === null;
	if (
		harness &&
		sessionId &&
		(sessionDead || sessionStopped || lost) &&
		!movedTo &&
		!recovering
	) {
		return (
			<AcpRecovery
				detail={failure ?? stored?.lastError ?? undefined}
				onStartNew={startFresh}
				{...(continuedInTerminal ? {} : { onResume: retryRecovery })}
				reason={continuedInTerminal ? "in-terminal" : "stopped"}
			/>
		);
	}

	if (!client || !sessionId) {
		if (failure && harness) {
			return (
				<AcpRecovery
					detail={failure}
					onStartNew={startFresh}
					reason={failedResume ? "no-transcript" : "not-started"}
				/>
			);
		}
		if (!harness) {
			return (
				<div className="flex h-full w-full items-center justify-center p-4 text-center text-muted-foreground text-xs">
					<Trans>This agent can't be opened as a chat.</Trans>
				</div>
			);
		}
		return draft();
	}

	return (
		<SessionView
			chatKey={terminalId}
			presetId={agent?.id}
			client={client}
			draftKey={draftKey}
			{...(recovering || checking || movedTo || transferredFrom === sessionId
				? {
						held: {
							queued: pendingPrompts,
							onQueue: onQueuePrompt,
							...(launched ? { launched } : {}),
						},
					}
				: {})}
			key={sessionId}
			onPendingPromptsSent={onPendingPromptsSent}
			onLaunchPromptDelivered={
				launchPrompt ? onLaunchPromptDelivered : undefined
			}
			agentLabel={agentLabel}
			agentSwitch={agentSwitch}
			onModeChange={onModeChange}
			canForkToWorktree={canForkToWorktree}
			isActive={isActive}
			onFork={fork}
			onEditMessage={onRewound ? onEditMessage : undefined}
			onRestartAndContinue={harness ? restartAndContinue : undefined}
			onStartNewChat={harness ? startNewChat : undefined}
			onUserPrompt={agent ? () => saveLastChatAgent(agent.id) : undefined}
			onSwitchAccount={async (setAccount) => {
				await switchAccount(setAccount);
			}}
			sessionAccount={sessionAccount}
			openDiff={onOpenDiff}
			openFile={onOpenFile}
			openLink={onOpenLink}
			getOpenFilePaths={getOpenFilePaths}
			onOpenHistory={onOpenHistory}
			onNewChat={newChat}
			onContinueInNewChat={continueInNewChat}
			onSessionState={(state) => {
				if (!mounted.current) return;
				if (state?.movedTo) return follow(state.movedTo);
				onSessionInfo(sessionInfoFromState(state, agent?.sessionId));
			}}
			pendingPrompts={pendingPrompts}
			terminalId={terminalId}
			workspaceId={workspaceId}
		/>
	);
}
