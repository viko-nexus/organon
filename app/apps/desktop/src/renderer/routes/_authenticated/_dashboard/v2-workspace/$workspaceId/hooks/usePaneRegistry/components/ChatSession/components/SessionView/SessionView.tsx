import { useLingui } from "@lingui/react/macro";
import type { SessionClient } from "@organon/chat/client";
import {
	deriveQueuedPrompts,
	runningTurnId as findRunningTurnId,
	latestSessionUsage,
	type OutboxEntry,
	presetForAnyHarness,
	type SessionSnapshot,
	userMessageText,
} from "@organon/chat/core";
import type {
	AvailableCommand,
	Decision,
	SessionConfigOption,
	SessionState,
	UserContent,
} from "@organon/chat/protocol";
import { useApprovals, useChatSession, useTimeline } from "@organon/chat/react";
import {
	ChatPaneActionsProvider,
	type OpenDiff,
	type OpenLink,
	type TurnChangesSource,
} from "@organon/chat-ui/ChatPaneActionsProvider";
import { ComposerDropZone } from "@organon/chat-ui/ComposerDropZone";
import { useStableList } from "@organon/chat-ui/hooks/useStableList";
import { MessageScroller } from "@organon/chat-ui/MessageScroller";
import type { ComposerDraft } from "@organon/chat-ui/PromptInput";
import { SessionHeader } from "@organon/chat-ui/SessionHeader";
import { CacheGuardNotice } from "@organon/chat-ui/SessionView/components/CacheGuardNotice";
import { ComposerChips } from "@organon/chat-ui/SessionView/components/ComposerChips";
import {
	type SwitchAccount,
	type SwitchableAgent,
	UsageLimitNotice,
} from "@organon/chat-ui/SessionView/components/UsageLimitNotice";
import { useAgentSignIn } from "@organon/chat-ui/SessionView/hooks/useAgentSignIn";
import { useFailureRecovery } from "@organon/chat-ui/SessionView/hooks/useFailureRecovery";
import { useLaunchPromptDelivered } from "@organon/chat-ui/SessionView/hooks/useLaunchPromptDelivered";
import { useMainSend } from "@organon/chat-ui/SessionView/hooks/useMainSend";
import { useMoveToBackground } from "@organon/chat-ui/SessionView/hooks/useMoveToBackground";
import { usePendingPrompts } from "@organon/chat-ui/SessionView/hooks/usePendingPrompts";
import { usePromptSuggestion } from "@organon/chat-ui/SessionView/hooks/usePromptSuggestion";
import { useRestoreUnsentPrompts } from "@organon/chat-ui/SessionView/hooks/useRestoreUnsentPrompts";
import { useStoredHistory } from "@organon/chat-ui/SessionView/hooks/useStoredHistory";
import { useSubagentNavigation } from "@organon/chat-ui/SessionView/hooks/useSubagentNavigation";
import { useSubagentTarget } from "@organon/chat-ui/SessionView/hooks/useSubagentTarget";
import { attemptFallbackSwitch } from "@organon/chat-ui/SessionView/utils/attemptFallbackSwitch";
import {
	cacheGuard,
	MIN_CONTEXT_TOKENS,
} from "@organon/chat-ui/SessionView/utils/cacheGuard";
import { escapeBack } from "@organon/chat-ui/SessionView/utils/escapeBack";
import { settledToolCalls } from "@organon/chat-ui/SessionView/utils/settledToolCalls";
import { subagentsInTurn } from "@organon/chat-ui/SessionView/utils/subagentsInTurn";
import { SubagentView } from "@organon/chat-ui/SubagentView";
import { Transcript, type TranscriptHandle } from "@organon/chat-ui/Transcript";
import { useChildrenByParent } from "@organon/chat-ui/Transcript/hooks/useChildrenByParent";
import { NestedItemsProvider } from "@organon/chat-ui/Transcript/providers/NestedItemsProvider";
import { SessionModeProvider } from "@organon/chat-ui/Transcript/providers/SessionModeProvider";
import { TranscriptPluginsProvider } from "@organon/chat-ui/Transcript/providers/TranscriptPluginsProvider";
import { TurnFailureActionsProvider } from "@organon/chat-ui/Transcript/providers/TurnFailureActionsProvider";
import { buildChatHandoffTranscript } from "@organon/chat-ui/utils/chatHandoffTranscript";
import { heldOutboxEntries } from "@organon/chat-ui/utils/heldOutboxEntries";
import {
	editableMessageIds,
	rewindTranscript,
} from "@organon/chat-ui/utils/messageEdit";
import { modelDisplayName } from "@organon/chat-ui/utils/modelDisplayName";
import {
	forgetNewChatHandoff,
	newChatHandoff,
	pendingNewChatHandoff,
	rememberNewChatHandoff,
} from "@organon/chat-ui/utils/newChatHandoff";
import { promptHistory } from "@organon/chat-ui/utils/promptHistory";
import { railMessages } from "@organon/chat-ui/utils/railMessages";
import { splitOutbox } from "@organon/chat-ui/utils/splitOutbox";
import { unrunPrompt } from "@organon/chat-ui/utils/unrunPrompt";
import {
	type DrawerExit,
	WorkDrawer,
	type WorkDrawerHandle,
} from "@organon/chat-ui/WorkDrawer";
import { NEW_CHAT_HANDOFF_REQUEST } from "@organon/shared/session-handoff";
import { ChatHistorySidebarScroller } from "@organon/ui/chat-history-sidebar";
import { useNow } from "@organon/ui/hooks/use-now";
import { toast } from "@organon/ui/sonner";
import { workspaceTrpc } from "@organon/workspace-client";
import type { ReactNode } from "react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { TerminalAgentBinding } from "renderer/hooks/host-service/useTerminalAgentBindings";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { usePluginMentionOptions } from "renderer/hooks/usePluginMentionOptions";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import {
	recordFeatureEvent,
	useRecordFeatureEventOnce,
} from "renderer/lib/feature-events";
import { useChatTurnSnapshotsEnabled } from "renderer/stores/chat-turn-snapshots";
import type { OpenFile } from "../../../../../../types";
import type { ChatEditRequest, ChatForkTarget } from "../../types";
import {
	type AccountChoice,
	type AgentChoice,
	type AgentSwitcher,
	Composer,
	type ComposerHandle,
	prependToDraft,
} from "../Composer";

const HANDOFF_SEND_TIMEOUT_MS = 5 * 60_000;

const RESUME_FOLLOW_PX = 24;
const NO_COMMANDS: AvailableCommand[] = [];
const NO_CONFIG_OPTIONS: SessionConfigOption[] = [];

function contentText(content: UserContent[]): string {
	return userMessageText({ content });
}

export function SessionView({
	presetId,
	agentLabel,
	agentSwitch,
	canForkToWorktree,
	chatKey,
	client,
	draftKey,
	headerLeft,
	held,
	storedSnapshot,
	isActive,
	onModeChange,
	pendingPrompts,
	onPendingPromptsSent,
	onLaunchPromptDelivered,
	onFork,
	onSwitchAccount,
	sessionAccount,
	onEditMessage,
	onRestartAndContinue,
	onStartNewChat,
	onUserPrompt,
	onSessionState,
	openDiff,
	openFile,
	openLink,
	getOpenFilePaths,
	onOpenHistory,
	terminalId,
	onNewChat,
	onContinueInNewChat,
	workspaceId,
}: {
	client: SessionClient;
	chatKey: string;
	presetId?: string;
	draftKey: string;
	workspaceId: string;
	terminalId?: string;
	headerLeft?: ReactNode;
	held?: {
		queued: UserContent[][];
		onQueue: (content: UserContent[]) => void;
		/** Already sent, so shown only until the transcript has a user message. */
		launched?: UserContent[];
	};
	isActive?: boolean;
	/** The chat as the database holds it, shown until the host sends the live one. */
	storedSnapshot?: SessionSnapshot | null;
	pendingPrompts: UserContent[][];
	onPendingPromptsSent: () => void;
	onLaunchPromptDelivered?: () => void;
	onSessionState?: (session: SessionState | null) => void;
	/** The mode the user picked, so a resumed session can start in it again. */
	onModeChange?: (modeId: string) => void;
	onSwitchAccount?: SwitchAccount;
	sessionAccount?: TerminalAgentBinding["account"];
	/**
	 * Absent when the agent cannot branch its own session. The transcript is
	 * built here because only this view holds the timeline; a branch into
	 * another worktree cannot resume the session and is told it instead.
	 */
	onFork?: ((target: ChatForkTarget, transcript: string) => void) | undefined;
	canForkToWorktree?: boolean;
	onEditMessage?: (request: ChatEditRequest) => void;
	/** Restarts the agent and sends `prompt` once it is back. */
	onRestartAndContinue?: (prompt: string) => Promise<boolean>;
	/** Resolves false when the new chat could not be started. */
	onStartNewChat?: () => Promise<boolean>;
	/** Called when the user sends a message, as opposed to anything sent for them. */
	onUserPrompt?: () => void;
	/** Names the speaker in a handed-over transcript. */
	agentLabel?: string;
	/** The transcript goes with the switch: the next agent cannot load this session. */
	agentSwitch?: {
		currentPresetId: string;
		currentConfigId?: string;
		/** The provider list entry the chat runs on. */
		currentKey?: string;
		via?: string;
		agents: AgentChoice[];
		/** The logins of the chat's own provider, when they are not tabs. */
		accounts?: AccountChoice[];
		onSwitchAccount?: (key: string) => void;
		/** The provider list entry the chat moves to by itself at a usage limit. */
		fallback?: {
			key: string;
			presetId: string;
			label: string;
			/** The agent asks before switching: offered on the limit notice, not done alone. */
			askFirst?: boolean;
		};
		onSwitch: (
			presetId: string,
			model: { id: string; label: string } | null,
			transcript: string,
			currentModeId: string | undefined,
			options?: {
				configId?: string;
				/** The provider list entry to move to. */
				key?: string;
				reason?: "usage_limit";
				/** Prompts waiting in this chat's queue, to send after the handoff. */
				queued?: UserContent[][];
			},
		) => Promise<boolean | undefined> | boolean | undefined;
	};
	openFile?: OpenFile;
	openDiff?: OpenDiff;
	openLink?: OpenLink;
	getOpenFilePaths?: () => ReadonlySet<string>;
	/** Opens the pane header's chat history picker, as `/resume` does. */
	onOpenHistory?: () => void;
	onNewChat?: () => void;
	/** Opens a new chat that starts from the handoff this chat wrote. */
	onContinueInNewChat?: (handoff: string) => void;
}) {
	const { t } = useLingui();
	const snapshotWorktree = useChatTurnSnapshotsEnabled();
	const session = useChatSession({
		client,
		sendEnabled: held === undefined,
		snapshotWorktree,
	});
	const composerRef = useRef<ComposerHandle>(null);
	const drawerRef = useRef<WorkDrawerHandle>(null);
	const transcriptRef = useRef<TranscriptHandle>(null);
	const paneRef = useRef<HTMLDivElement>(null);
	const { outbox, discardPrompt } = session;
	const openDraftKey = useRef(draftKey);
	const restoreDraft = useCallback(
		(draft: ComposerDraft, originKey: string) => {
			if (originKey !== openDraftKey.current) {
				prependToDraft(originKey, [draft], originKey === draftKey);
				return;
			}
			composerRef.current?.restoreDraft(draft);
			composerRef.current?.focus();
		},
		[draftKey],
	);
	const sentDrafts = useRef(new Map<string, ComposerDraft>());
	const draftOf = useCallback(
		(entry: OutboxEntry): ComposerDraft =>
			sentDrafts.current.get(entry.clientId) ?? {
				segments: [{ type: "text", text: contentText(entry.content) }],
				attachments: [],
			},
		[],
	);
	useEffect(() => {
		const failed = outbox.filter((entry) => entry.state === "failed");
		if (failed.length === 0) return;
		for (const entry of failed) {
			discardPrompt(entry.clientId);
			restoreDraft(draftOf(entry), draftKey);
			sentDrafts.current.delete(entry.clientId);
		}
		toast.error(
			t({ message: "Couldn't send your message. It's back in the composer." }),
		);
	}, [outbox, discardPrompt, restoreDraft, draftOf, draftKey, t]);
	useEffect(() => {
		const live = new Set(outbox.map((entry) => entry.clientId));
		for (const clientId of sentDrafts.current.keys()) {
			if (!live.has(clientId)) sentDrafts.current.delete(clientId);
		}
	}, [outbox]);
	useRestoreUnsentPrompts(draftKey, outbox, draftOf);
	const shownSnapshot = useStoredHistory(storedSnapshot, session.snapshot);
	const timeline = useTimeline(shownSnapshot, { nestChildItems: true });
	const rail = useStableList(
		useMemo(() => railMessages(timeline), [timeline]),
		(previous, next) =>
			previous.id === next.id &&
			previous.role === next.role &&
			previous.preview === next.preview,
	);
	const approvals = useApprovals(session.snapshot);
	const harness = session.snapshot.session?.harness;
	const history = useStableList(
		useMemo(() => promptHistory(timeline, harness), [timeline, harness]),
	);

	const configOptions = session.snapshot.session?.configOptions;

	usePendingPrompts({
		held: held !== undefined,
		onSent: onPendingPromptsSent,
		prompts: pendingPrompts,
		ready: session.status === "ready",
		sendPrompt: session.sendPrompt,
	});

	const sessionState = session.snapshot.session;
	useEffect(() => {
		onSessionState?.(sessionState ?? null);
	}, [sessionState, onSessionState]);

	const runningTurnId = useMemo(
		() => findRunningTurnId(session.snapshot.turns),
		[session.snapshot.turns],
	);
	const { preferences } = useV2UserPreferences();
	const promptSuggestion = usePromptSuggestion({
		enabled: preferences.chatPromptSuggestions,
		agent: presetId,
		items: session.snapshot.items,
		turns: session.snapshot.turns,
		turnRunning: runningTurnId !== null,
	});
	const runningGroup = useMemo(
		() => timeline.find((group) => group.turnId === runningTurnId),
		[timeline, runningTurnId],
	);
	const liveRefreshKey = useMemo(
		() => settledToolCalls(runningGroup),
		[runningGroup],
	);
	const runningTurnSubagents = useMemo(
		() => subagentsInTurn(runningGroup),
		[runningGroup],
	);
	const turnChanges = useMemo<TurnChangesSource>(
		() => ({
			sessionId: client.sessionId,
			load: (turnId, live, anchorItemIds) =>
				client.getTurnChanges({
					workspaceId,
					turnId,
					live,
					...(anchorItemIds?.length ? { anchorItemIds } : {}),
				}),
			undo: (turnId, paths, anchorItemIds) =>
				client.undoTurnFiles({
					workspaceId,
					turnId,
					paths,
					...(anchorItemIds?.length ? { anchorItemIds } : {}),
				}),
		}),
		[client, workspaceId],
	);
	const worktreePath = workspaceTrpc.workspace.get.useQuery({
		id: workspaceId,
	}).data?.worktreePath;
	const sessionUsage = useMemo(
		() => latestSessionUsage(session.snapshot.turns),
		[session.snapshot.turns],
	);
	// When the last turn ended; null while one runs or before the first.
	const idleSinceMs = useMemo(() => {
		let last: number | null = null;
		for (const turn of session.snapshot.turns.values()) {
			if (turn.status === "running") return null;
			if (
				turn.completedAtMs !== undefined &&
				(last === null || turn.completedAtMs > last)
			) {
				last = turn.completedAtMs;
			}
		}
		return last;
	}, [session.snapshot.turns]);
	const guardsCache =
		presetId === "claude" &&
		!agentSwitch?.via &&
		idleSinceMs !== null &&
		(sessionUsage?.contextUsed ?? 0) >= MIN_CONTEXT_TOKENS;
	const cacheNow = useNow(30_000, guardsCache);
	const [cacheDismissedAt, setCacheDismissedAt] = useState<number | null>(null);
	const cacheWarning =
		guardsCache && sessionUsage && cacheDismissedAt !== idleSinceMs
			? cacheGuard({
					contextUsed: sessionUsage.contextUsed,
					idleSinceMs,
					now: cacheNow.getTime(),
				})
			: null;

	const snapshotItems = session.snapshot.items;
	useLaunchPromptDelivered(snapshotItems, onLaunchPromptDelivered);
	const queuedPrompts = useStableList(
		useMemo(
			() => deriveQueuedPrompts({ items: snapshotItems }),
			[snapshotItems],
		),
	);
	const queuedRef = useRef(queuedPrompts);
	queuedRef.current = queuedPrompts;

	const focusComposer = useCallback(() => composerRef.current?.focus(), []);
	const openFind = useCallback(() => transcriptRef.current?.openFind(), []);
	const [revealMessageId, setRevealMessageId] = useState<string | null>(null);
	const clearRevealMessage = useCallback(() => setRevealMessageId(null), []);
	const returnToComposer = useCallback(
		(exit: DrawerExit) => composerRef.current?.returnFocus(exit === "history"),
		[],
	);
	const enterDrawer = useCallback(
		(options: { actionableOnly: boolean }) =>
			drawerRef.current?.focusLast(options) ?? false,
		[],
	);
	const timelineRef = useRef(timeline);
	timelineRef.current = timeline;
	const snapshotRef = useRef(session.snapshot);
	snapshotRef.current = session.snapshot;
	const forkWithTranscript = useCallback(
		(target: ChatForkTarget) =>
			onFork?.(
				target,
				buildChatHandoffTranscript(
					timelineRef.current,
					snapshotRef.current,
					agentLabel ?? "Agent",
				),
			),
		[onFork, agentLabel],
	);
	const agentSwitcher = useMemo<AgentSwitcher | undefined>(
		() =>
			agentSwitch && {
				currentPresetId: agentSwitch.currentPresetId,
				currentConfigId: agentSwitch.currentConfigId,
				currentKey: agentSwitch.currentKey,
				via: agentSwitch.via,
				agents: agentSwitch.agents,
				accounts: agentSwitch.accounts,
				onSwitchAccount: agentSwitch.onSwitchAccount,
				onSwitch: (presetId, model, configId, key) =>
					agentSwitch.onSwitch(
						presetId,
						model,
						buildChatHandoffTranscript(
							timelineRef.current,
							snapshotRef.current,
							agentLabel ?? "Agent",
						),
						snapshotRef.current.session?.modeId,
						{
							...(configId ? { configId } : {}),
							...(key ? { key } : {}),
							queued: queuedRef.current.map((prompt) => prompt.content),
						},
					),
			},
		[agentSwitch, agentLabel],
	);
	const {
		cancelTurn,
		loadOlder,
		respondToApproval,
		sendPrompt,
		setConfigOption,
		setMode,
		stopBackgroundTask,
	} = session;
	const loaded = session.status === "ready";
	// The request's clientId while this chat writes the handoff for a new one.
	// Kept per session outside the view too, so a remount does not lose it.
	const chatSessionId = client.sessionId;
	const [handoffClientId, setHandoffClientId] = useState<string | null>(() =>
		pendingNewChatHandoff(chatSessionId),
	);
	const [unsentHandoffId, setUnsentHandoffId] = useState<string | null>(null);
	const handledHandoffId = useRef<string | null>(null);
	const continueInNewChat = useMemo(
		() =>
			onContinueInNewChat
				? () => {
						const entry = sendPrompt([
							{ type: "text", text: NEW_CHAT_HANDOFF_REQUEST },
						]);
						rememberNewChatHandoff(chatSessionId, entry.clientId);
						setHandoffClientId(entry.clientId);
					}
				: undefined,
		[onContinueInNewChat, sendPrompt, chatSessionId],
	);
	// The same new chat, seeded with this chat's own messages: no model call.
	const continueInNewChatLocally = useMemo(
		() =>
			onContinueInNewChat
				? () => {
						const transcript = buildChatHandoffTranscript(
							timelineRef.current,
							snapshotRef.current,
							agentLabel ?? "Agent",
						);
						if (transcript.trim()) onContinueInNewChat(transcript);
					}
				: undefined,
		[onContinueInNewChat, agentLabel],
	);
	useEffect(() => {
		if (!handoffClientId) return;
		// A request that never reaches the agent (offline, discarded) gives up.
		const timer = setTimeout(
			() => setUnsentHandoffId(handoffClientId),
			HANDOFF_SEND_TIMEOUT_MS,
		);
		return () => clearTimeout(timer);
	}, [handoffClientId]);
	useEffect(() => {
		if (!handoffClientId || !onContinueInNewChat) return;
		const handoff = newChatHandoff(
			session.snapshot,
			handoffClientId,
			session.outbox,
		);
		const gaveUp =
			handoff.state === "waiting" &&
			!handoff.started &&
			unsentHandoffId === handoffClientId;
		if (handoff.state === "waiting" && !gaveUp) return;
		if (handledHandoffId.current === handoffClientId) return;
		handledHandoffId.current = handoffClientId;
		forgetNewChatHandoff(chatSessionId);
		setHandoffClientId(null);
		if (handoff.state === "ready") onContinueInNewChat(handoff.text);
		else
			toast.error(
				t({
					message:
						"The summary for a new chat did not finish. Try again when the agent is idle.",
				}),
			);
	}, [
		handoffClientId,
		unsentHandoffId,
		onContinueInNewChat,
		session.snapshot,
		session.outbox,
		chatSessionId,
		t,
	]);
	const onRespond = useCallback(
		(approvalId: string, decision: Decision) => {
			if (loaded) void respondToApproval(approvalId, decision);
		},
		[respondToApproval, loaded],
	);
	const onSetMode = useCallback(
		(modeId: string) => {
			onModeChange?.(modeId);
			void setMode(modeId);
		},
		[onModeChange, setMode],
	);
	const editableIdList = useStableList(
		useMemo(
			() => [...editableMessageIds(timeline, harness)],
			[timeline, harness],
		),
	);
	const editableIds = useMemo(() => new Set(editableIdList), [editableIdList]);
	const editable = onEditMessage !== undefined && held === undefined;
	const editMessage = useMemo(
		() =>
			editable && onEditMessage
				? (itemId: string, text: string) => {
						if (runningTurnId) {
							toast.error(
								t({ message: "Stop the agent before you edit a message" }),
							);
							return;
						}
						onEditMessage({
							itemId,
							messageText: text,
							transcript: rewindTranscript(
								timelineRef.current,
								itemId,
								snapshotRef.current,
								agentLabel ?? "Agent",
							),
						});
					}
				: undefined,
		[editable, onEditMessage, runningTurnId, agentLabel, t],
	);
	const holdPrompt = held?.onQueue;
	const onAnswerFailed = useCallback(
		(draft: ComposerDraft) => {
			restoreDraft(draft, draftKey);
			toast.error(
				t({
					message: "Couldn't send your message. It's back in the composer.",
				}),
			);
		},
		[restoreDraft, draftKey, t],
	);
	const sendKeepingDraft = useCallback(
		(
			content: UserContent[],
			options: { expectedTurnId: string } | undefined,
			draft: ComposerDraft,
		) => {
			const entry = sendPrompt(content, options);
			sentDrafts.current.set(entry.clientId, draft);
			return entry;
		},
		[sendPrompt],
	);
	const onSend = useMainSend({
		approvals,
		holdPrompt,
		loaded,
		onAnswerFailed,
		onUserPrompt,
		respondToApproval,
		runningTurnId,
		sendPrompt: sendKeepingDraft,
	});
	const {
		focusedId: focusedSubagentId,
		openSubagent,
		goBack,
	} = useSubagentNavigation({
		chatKey,
		items: session.snapshot.items,
	});
	const shownSubagentId = useRef(focusedSubagentId);
	useEffect(() => {
		if (shownSubagentId.current === focusedSubagentId) return;
		shownSubagentId.current = focusedSubagentId;
		focusComposer();
	}, [focusedSubagentId, focusComposer]);
	const restoreUnsent = useCallback(
		(content: UserContent[], originKey: string) =>
			restoreDraft(
				{
					segments: [{ type: "text", text: contentText(content) }],
					attachments: [],
				},
				originKey,
			),
		[restoreDraft],
	);
	const onStopTask = useCallback(
		(taskId: string) =>
			stopBackgroundTask(taskId)
				.then((stopped) => {
					if (!stopped) throw new Error("the agent did not stop the task");
				})
				.catch((error: unknown) => {
					console.warn("[SessionView] could not stop task", error);
					toast.error(t({ message: "Couldn't stop the background task" }));
				}),
		[stopBackgroundTask, t],
	);
	const subagent = useSubagentTarget({
		client,
		items: session.snapshot.items,
		focusedId: focusedSubagentId,
		draftKey,
		onSend,
		onStop: onStopTask,
		onUnsent: restoreUnsent,
	});
	openDraftKey.current = subagent.draftKey;

	const onBackgroundSubagent = useMoveToBackground(client);
	const plugins = usePluginMentionOptions();
	const childrenByParent = useChildrenByParent(shownSnapshot);
	const nestedItems = useMemo(
		() => ({
			snapshot: shownSnapshot,
			childrenByParent,
			requestItemBodies: session.requestItemBodies,
			respondToApproval: onRespond,
			openSubagent,
			moveToBackground: onBackgroundSubagent,
		}),
		[
			shownSnapshot,
			childrenByParent,
			session.requestItemBodies,
			onRespond,
			openSubagent,
			onBackgroundSubagent,
		],
	);
	const awaitingBackground = sessionState?.awaitingBackground === true;
	const onCancelTurn = useMemo(
		() =>
			loaded && runningTurnId && !awaitingBackground && !held
				? () => void cancelTurn(runningTurnId, { pauseQueue: true })
				: null,
		[loaded, runningTurnId, awaitingBackground, cancelTurn, held],
	);
	const sentOutbox = useMemo(
		() => splitOutbox(session.outbox, runningTurnId !== null),
		[session.outbox, runningTurnId],
	);
	const sendingPrompts = useMemo(
		() =>
			sentOutbox.queue.filter(
				(sending) =>
					!queuedPrompts.some((prompt) => prompt.clientId === sending.clientId),
			),
		[sentOutbox.queue, queuedPrompts],
	);
	const promptQueue = useMemo(
		() => ({
			prompts: queuedPrompts,
			sending: sendingPrompts,
			paused: sessionState?.queuePaused === true,
			pausedByLimit:
				sessionState?.usageLimit !== undefined ||
				sessionState?.queuePausedByLimit === true,
			pausedByShutdown: sessionState?.queuePausedByShutdown === true,
			actionable: sessionState?.queueControls === true,
			remove: session.removeQueuedPrompt,
			resume: session.resumeQueue,
			steer: session.steerQueuedPrompt,
			update: session.updateQueuedPrompt,
		}),
		[
			queuedPrompts,
			sendingPrompts,
			sessionState?.queuePaused,
			sessionState?.usageLimit,
			sessionState?.queuePausedByLimit,
			sessionState?.queuePausedByShutdown,
			sessionState?.queueControls,
			session.removeQueuedPrompt,
			session.resumeQueue,
			session.steerQueuedPrompt,
			session.updateQueuedPrompt,
		],
	);

	const limit = sessionState?.usageLimit;
	const respondToUsageLimit = session.respondToUsageLimit;
	const hostUrl = useWorkspaceHostUrl(workspaceId);
	const usageLimit = useMemo(() => {
		if (!limit) return undefined;
		const preset = harness ? presetForAnyHarness(harness) : undefined;
		const agent: SwitchableAgent | undefined =
			preset === "claude" ? "claude" : preset === "codex" ? "codex" : undefined;
		return {
			limit,
			respond: respondToUsageLimit,
			modelLabel: limit.model
				? modelDisplayName(limit.model, configOptions ?? [])
				: undefined,
			agent,
			hostUrl,
			sessionAccount,
			onSwitchAccount,
		};
	}, [
		limit,
		respondToUsageLimit,
		harness,
		configOptions,
		hostUrl,
		onSwitchAccount,
		sessionAccount,
	]);

	// A limit present on load stays manual; a new limit retries until its move is accepted.
	const limitKey = limit
		? `${limit.window ?? ""}:${limit.resetsAtMs ?? ""}`
		: null;
	const seenLimitKey = useRef<string | null | undefined>(undefined);
	const pendingLimitKey = useRef<string | null>(null);
	const movedForLimit = useRef<string | null>(null);
	const movingForLimit = useRef(false);
	const [fallbackRetry, setFallbackRetry] = useState(0);
	// biome-ignore lint/correctness/useExhaustiveDependencies: retry ticks rerun a pending move after the recovery lock releases
	useEffect(() => {
		if (!loaded) return;
		if (seenLimitKey.current === undefined) {
			seenLimitKey.current = limitKey;
			return;
		}
		if (limitKey !== seenLimitKey.current) {
			seenLimitKey.current = limitKey;
			pendingLimitKey.current = limitKey;
		}
		const fallback = agentSwitch?.fallback;
		if (
			!limitKey ||
			pendingLimitKey.current !== limitKey ||
			!fallback ||
			fallback.askFirst ||
			held ||
			limit?.resumeAtReset
		)
			return;
		if (movedForLimit.current === limitKey) return;
		const timer = setTimeout(
			() => setFallbackRetry((value) => value + 1),
			1_000,
		);
		if (!movingForLimit.current) {
			movingForLimit.current = true;
			void attemptFallbackSwitch(movedForLimit, limitKey, () =>
				agentSwitch.onSwitch(
					fallback.presetId,
					null,
					buildChatHandoffTranscript(
						timelineRef.current,
						snapshotRef.current,
						agentLabel ?? "Agent",
					),
					snapshotRef.current.session?.modeId,
					{
						key: fallback.key,
						reason: "usage_limit",
						queued: queuedRef.current.map((prompt) => prompt.content),
					},
				),
			).finally(() => {
				movingForLimit.current = false;
			});
		}
		return () => clearTimeout(timer);
	}, [
		loaded,
		limitKey,
		limit?.resumeAtReset,
		agentSwitch,
		held,
		agentLabel,
		fallbackRetry,
	]);

	// One click per limit: a second would start a second move.
	const offeredSwitchFor = useRef<string | null | undefined>(undefined);
	// What the automatic move does, when the person chooses it on the notice.
	const switchToFallback = () => {
		const fallback = agentSwitch?.fallback;
		if (!fallback || offeredSwitchFor.current === limitKey) return;
		offeredSwitchFor.current = limitKey;
		void agentSwitch.onSwitch(
			fallback.presetId,
			null,
			buildChatHandoffTranscript(
				timelineRef.current,
				snapshotRef.current,
				agentLabel ?? "Agent",
			),
			snapshotRef.current.session?.modeId,
			{
				key: fallback.key,
				reason: "usage_limit",
				queued: queuedRef.current.map((prompt) => prompt.content),
			},
		);
	};

	const showsUsageLimit = Boolean(usageLimit) && !held;
	useRecordFeatureEventOnce(
		showsUsageLimit ? `${client.sessionId}:${limitKey}` : null,
		"usage_limit_shown",
		{
			harness: harness ?? null,
			window: limit?.window ?? null,
			model: limit?.model ?? null,
			resetsAtMs: limit?.resetsAtMs ?? null,
			hasFallback: Boolean(agentSwitch?.fallback),
			sessionId: client.sessionId ?? null,
		},
	);
	const showsCacheGuard =
		!showsUsageLimit &&
		Boolean(cacheWarning && sessionUsage) &&
		!held &&
		handoffClientId === null &&
		queuedPrompts.length === 0;
	useRecordFeatureEventOnce(
		showsCacheGuard ? `${client.sessionId}:${idleSinceMs}` : null,
		"cache_guard_shown",
		{
			contextUsed: sessionUsage?.contextUsed ?? null,
			minutesLeft: cacheWarning?.minutesLeft ?? null,
			sessionId: client.sessionId ?? null,
		},
	);
	const recordCacheGuardAction = (action: string) =>
		recordFeatureEvent("cache_guard_action", {
			action,
			contextUsed: sessionUsage?.contextUsed ?? null,
			sessionId: client.sessionId ?? null,
		});

	const heldQueued = held?.queued;
	const heldLaunched = held?.launched;
	const heldOutbox = useMemo(
		() =>
			heldOutboxEntries(heldQueued ?? [], {
				launched: heldLaunched,
				items: snapshotItems,
			}),
		[heldLaunched, heldQueued, snapshotItems],
	);
	const transcriptOutbox = useMemo(
		() =>
			heldOutbox.length > 0
				? [...sentOutbox.transcript, ...heldOutbox]
				: sentOutbox.transcript,
		[sentOutbox.transcript, heldOutbox],
	);
	const booting = sessionState?.status === "starting";
	const openModelPicker = useCallback(
		() => composerRef.current?.openModelPicker(),
		[],
	);
	const { manualSignIn, openAgentSettings, agentSignIn } =
		useAgentSignIn(presetId);
	const { failureActions, onSetConfigOption, onModelPickerOpenChange } =
		useFailureRecovery({
			blocked:
				!loaded ||
				booting ||
				held !== undefined ||
				runningTurnId !== null ||
				approvals.length > 0 ||
				outbox.length > 0,
			configOptions,
			manualSignIn,
			openAgentSettings,
			agentSignIn,
			lastPrompt: unrunPrompt(timeline),
			onRestartAndContinue,
			onStartNewChat,
			openModelPicker,
			sendPrompt,
			setConfigOption,
		});
	const composerQueue = held ? undefined : promptQueue;
	const drawerQueue = subagent.target === undefined ? composerQueue : undefined;

	// w-full because the pane lays its children out in a row: without it this
	// sizes to its content and leaves the right of the pane empty.
	return (
		<ChatPaneActionsProvider
			editMessage={editMessage}
			editableMessageIds={editableIds}
			openDiff={openDiff}
			turnChanges={turnChanges}
			openFile={openFile}
			openLink={openLink}
			getOpenFilePaths={getOpenFilePaths}
			workspaceId={workspaceId}
			worktreePath={worktreePath}
		>
			<ComposerDropZone
				className="flex h-full min-h-0 w-full min-w-0 flex-col"
				onKeyDown={escapeBack(focusedSubagentId ? goBack : undefined)}
				ref={paneRef}
			>
				{/* Only worth a row when it carries a control: the pane header above
				    already names the agent, and harness/status/connection repeated
				    under it read louder than the transcript. */}
				{headerLeft && (
					<SessionHeader
						connection={session.connection}
						left={headerLeft}
						session={session.snapshot.session}
					/>
				)}
				<MessageScroller.Provider
					autoScroll
					defaultScrollPosition="end"
					scrollEdgeThreshold={RESUME_FOLLOW_PX}
					scrollPreviousItemPeek={0}
				>
					<div className="@container relative flex min-h-0 flex-1">
						<SessionModeProvider value={sessionState?.modeId}>
							<TranscriptPluginsProvider value={plugins}>
								<NestedItemsProvider value={nestedItems}>
									{focusedSubagentId ? (
										<SubagentView
											itemId={focusedSubagentId}
											queued={subagent.queued}
										/>
									) : (
										<TurnFailureActionsProvider value={failureActions}>
											<Transcript
												approvals={approvals}
												canForkToWorktree={canForkToWorktree}
												groups={timeline}
												hasOlder={session.hasOlder}
												isActive={isActive}
												onCloseFind={focusComposer}
												onDiscardPrompt={session.discardPrompt}
												onFork={onFork ? forkWithTranscript : undefined}
												onLoadOlder={loadOlder}
												onRequestItemBodies={session.requestItemBodies}
												onRespond={onRespond}
												onMessageRevealed={clearRevealMessage}
												onRetryPrompt={session.retryPrompt}
												outbox={transcriptOutbox}
												ref={transcriptRef}
												revealMessageId={revealMessageId}
												sessionId={client.sessionId}
												snapshot={shownSnapshot}
											/>
										</TurnFailureActionsProvider>
									)}
								</NestedItemsProvider>
							</TranscriptPluginsProvider>
						</SessionModeProvider>
						{!focusedSubagentId && rail.length > 1 && (
							<ChatHistorySidebarScroller
								className="absolute inset-y-0 left-0 my-auto hidden h-fit max-h-full flex-col pl-3 @[56rem]:flex"
								messages={rail}
								onMessageSelect={setRevealMessageId}
							/>
						)}
					</div>
				</MessageScroller.Provider>
				{!focusedSubagentId && (
					<ComposerChips
						backgroundTasks={sessionState?.backgroundTasks}
						hiddenSubagents={
							awaitingBackground ? undefined : runningTurnSubagents
						}
						liveRefreshKey={liveRefreshKey}
						onMoveToBackground={onBackgroundSubagent}
						onOpenSubagent={openSubagent}
						onStopTask={onStopTask}
						runningTurnId={runningTurnId}
						sessionId={client.sessionId}
						terminalId={terminalId}
					/>
				)}
				<WorkDrawer
					notice={
						usageLimit && !held ? (
							<UsageLimitNotice
								agent={usageLimit.agent}
								hostUrl={usageLimit.hostUrl}
								limit={usageLimit.limit}
								modelLabel={usageLimit.modelLabel}
								onRespond={(action) => {
									recordFeatureEvent("usage_limit_action", {
										action,
										sessionId: client.sessionId ?? null,
									});
									usageLimit.respond(action);
								}}
								onSwitchAccount={usageLimit.onSwitchAccount}
								sessionAccount={usageLimit.sessionAccount}
								switchOffer={
									agentSwitch?.fallback?.askFirst
										? {
												label: agentSwitch.fallback.label,
												onSwitch: switchToFallback,
											}
										: undefined
								}
							/>
						) : cacheWarning &&
							sessionUsage &&
							!held &&
							handoffClientId === null &&
							queuedPrompts.length === 0 ? (
							<CacheGuardNotice
								contextUsed={sessionUsage.contextUsed}
								minutesLeft={cacheWarning.minutesLeft}
								onCompact={
									sessionState?.availableCommands?.some(
										(command) => command.name === "compact",
									)
										? () => {
												recordCacheGuardAction("compact");
												setCacheDismissedAt(idleSinceMs);
												sendPrompt([{ type: "text", text: "/compact" }]);
											}
										: undefined
								}
								onContinueInNewChat={
									continueInNewChatLocally
										? () => {
												recordCacheGuardAction("continue_without_summary");
												setCacheDismissedAt(idleSinceMs);
												continueInNewChatLocally();
											}
										: undefined
								}
								onDismiss={() => {
									recordCacheGuardAction("dismiss");
									setCacheDismissedAt(idleSinceMs);
								}}
							/>
						) : undefined
					}
					onExit={returnToComposer}
					paneRef={paneRef}
					queue={drawerQueue}
					ref={drawerRef}
				/>
				<Composer
					presetId={presetId}
					sessionId={client.sessionId}
					agentSwitcher={agentSwitcher}
					availableCommands={sessionState?.availableCommands ?? NO_COMMANDS}
					configOptions={sessionState?.configOptions ?? NO_CONFIG_OPTIONS}
					onSetConfigOption={onSetConfigOption}
					onModelPickerOpenChange={onModelPickerOpenChange}
					modes={sessionState?.availableModes}
					currentModeId={sessionState?.modeId}
					onSetMode={onSetMode}
					draftKey={subagent.draftKey}
					draftPersisted={subagent.target === undefined}
					inputRef={composerRef}
					history={history}
					promptSuggestion={subagent.target ? null : promptSuggestion}
					isActive={isActive}
					onCancelTurn={onCancelTurn}
					escapeGoesBack={focusedSubagentId !== null}
					onEnterDrawer={enterDrawer}
					onSend={subagent.onSend}
					target={subagent.target}
					onOpenHistory={onOpenHistory}
					sessionUsage={sessionUsage}
					turnRunning={runningTurnId !== null}
					promptPending={heldOutbox.length > 0}
					awaitingBackground={awaitingBackground}
					terminalId={terminalId}
					agentLabel={agentLabel}
					onNewChat={onNewChat}
					onContinueInNewChat={
						handoffClientId === null ? continueInNewChat : undefined
					}
					onContinueInNewChatLocally={
						handoffClientId === null ? continueInNewChatLocally : undefined
					}
					onFork={onFork ? forkWithTranscript : undefined}
					canForkToWorktree={canForkToWorktree}
					onOpenFind={focusedSubagentId ? undefined : openFind}
					usageLimited={!held && usageLimit !== undefined}
					workspaceId={workspaceId}
				/>
			</ComposerDropZone>
		</ChatPaneActionsProvider>
	);
}
