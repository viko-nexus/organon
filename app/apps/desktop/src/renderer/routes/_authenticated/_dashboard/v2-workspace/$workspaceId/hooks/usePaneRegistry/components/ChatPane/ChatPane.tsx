import { useLingui } from "@lingui/react/macro";
import type { RendererContext } from "@organon/panes";
import { useCallback, useMemo, useRef } from "react";
import { LinkHoverHint } from "renderer/lib/clickPolicy";
import type { OpenReviewDiff } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/useReviewCommentNavigation";
import { useRightPaneLinkTarget } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/providers/RightPaneLinkTargetProvider";
import type {
	ChatPaneData,
	OpenFile,
	PaneViewerData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { freshChatAgent } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/freshChatAgent";
import { openFilePathsIn } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/openFilePathsIn";
import type { ProviderLaunch } from "renderer/routes/_authenticated/utils/providerEntries";
import { useLinkClickHint } from "../../hooks/useLinkClickHint";
import { openChatHistory } from "../../utils/chatHistoryOpen";
import { forkedChatPaneData } from "../../utils/forkedChatPaneData";
import type { OpenDiff } from "../ChatSession/providers/ChatPaneActionsProvider";
import { AcpChatPane } from "./components/AcpChatPane";
import { EarlierChats } from "./components/AcpChatPane/components/EarlierChats";
import { AgentChatPane } from "./components/AgentChatPane";
import { MoveNotices } from "./components/MoveNotices";
import { useOpenChatLink } from "./hooks/useOpenChatLink";
import { useOpenChatPage } from "./hooks/useOpenChatPage";
import { paneMoves, withMove } from "./utils/chatMoves";
import { followedChatPaneData } from "./utils/followedChatPaneData";
import {
	pendingChatPrompts,
	prependChatPrompts,
} from "./utils/pendingChatPrompts";
import { restartedChatPaneData } from "./utils/restartedChatPaneData";
import { sessionInfoPaneData } from "./utils/sessionInfoPaneData";
import { switchedChatPaneData } from "./utils/switchedChatPaneData";

export function ChatPane({
	ctx,
	onOpenDiff,
	onOpenFile,
	onRevealPath,
	workspaceId,
}: {
	ctx: RendererContext<PaneViewerData>;
	workspaceId: string;
	onOpenDiff: OpenReviewDiff;
	onOpenFile: OpenFile;
	onRevealPath: (path: string, options?: { isDirectory?: boolean }) => void;
}) {
	const { t } = useLingui();
	const data = ctx.pane.data as ChatPaneData;
	const openPage = useOpenChatPage(ctx.store);
	const { hint, showHint } = useLinkClickHint();
	const openLink = useOpenChatLink({
		store: ctx.store,
		workspaceId,
		onOpenFile,
		onRevealPath,
		showHint,
	});
	const rightPane = useRightPaneLinkTarget();
	const fileViewerStore = rightPane?.store ?? ctx.store;
	const getOpenFilePaths = useCallback(
		() => new Set(openFilePathsIn(fileViewerStore.getState())),
		[fileViewerStore],
	);
	const latest = useRef(data);
	latest.current = data;
	const paneId = ctx.pane.id;
	const onOpenHistory = useCallback(() => openChatHistory(paneId), [paneId]);
	const openDiff = useCallback<OpenDiff>(
		(filter, path) =>
			onOpenDiff(path ?? "", false, undefined, undefined, undefined, filter),
		[onOpenDiff],
	);
	const agentId = data.agent?.id;
	const agentConfigId = data.agent?.configId;
	const store = ctx.store;
	const onNewChat = useCallback(
		(label: string | undefined, launch?: ProviderLaunch) => {
			if (!agentId) return;
			store.getState().addTab({
				panes: [
					{
						kind: "chat-v3",
						...(label ? { titleOverride: label } : {}),
						data: {
							terminalId: crypto.randomUUID(),
							sessionId: null,
							agent: launch
								? {
										id: launch.presetId,
										...(launch.configId ? { configId: launch.configId } : {}),
									}
								: freshChatAgent({ id: agentId, configId: agentConfigId }),
							...(launch?.providerEntryKey
								? { providerEntryKey: launch.providerEntryKey }
								: {}),
							...(launch?.model ? { chatModelId: launch.model } : {}),
						} satisfies ChatPaneData,
					},
				],
			});
		},
		[agentId, agentConfigId, store],
	);
	const { pendingPrompt, pendingAttachments, queuedPrompts } = data;
	const pendingPrompts = useMemo(
		() =>
			pendingChatPrompts({ pendingPrompt, pendingAttachments, queuedPrompts }),
		[pendingPrompt, pendingAttachments, queuedPrompts],
	);

	const clearPendingPrompts = () => {
		const {
			pendingPrompt: _sent,
			pendingAttachments: _attached,
			queuedPrompts: _queued,
			...rest
		} = latest.current;
		latest.current = rest;
		ctx.actions.updateData(rest);
	};

	const clearLaunchPrompt = useCallback(() => {
		const { launchPrompt: _delivered, ...rest } = latest.current;
		latest.current = rest;
		ctx.actions.updateData(rest);
	}, [ctx.actions]);

	if (data.agentSession) {
		return (
			<>
				<AgentChatPane
					agentSessionId={data.agentSession.id}
					agentName={data.agentSession.agentName}
					workspaceId={workspaceId}
					isActive={ctx.isActive}
					pendingPrompts={pendingPrompts}
					onPendingPromptsSent={clearPendingPrompts}
					onOpenFile={onOpenFile}
					onOpenPage={openPage}
					onOpenLink={openLink}
					getOpenFilePaths={getOpenFilePaths}
					onOpenHistory={onOpenHistory}
				/>
				<LinkHoverHint
					hoverLabel={null}
					hoverPosition={null}
					clickHint={hint}
				/>
			</>
		);
	}

	const acpPane = (
		<AcpChatPane
			key={`${data.draftId ?? data.terminalId}:${data.agent?.id}`}
			agent={data.agent}
			providerEntryKey={data.providerEntryKey}
			onProviderEntryChange={(providerEntryKey) => {
				latest.current = { ...latest.current, providerEntryKey };
				ctx.actions.updateData(latest.current);
			}}
			draftId={data.draftId}
			isActive={ctx.isActive}
			onPendingPromptsSent={clearPendingPrompts}
			onLaunchPromptDelivered={clearLaunchPrompt}
			onQueuePrompt={(content) => {
				latest.current = {
					...latest.current,
					queuedPrompts: [...(latest.current.queuedPrompts ?? []), content],
				};
				ctx.actions.updateData(latest.current);
			}}
			onRestoreQueuedPrompts={(prompts) => {
				latest.current = prependChatPrompts(latest.current, prompts);
				ctx.actions.updateData(latest.current);
			}}
			pendingPrompts={pendingPrompts}
			launchPrompt={data.launchPrompt}
			agentProfileId={data.agentProfileId}
			modelId={data.chatModelId}
			effortId={data.chatEffortId}
			modeId={data.chatModeId}
			onSessionInfo={(info) => {
				const next = sessionInfoPaneData(latest.current, info);
				if (!next) return;
				latest.current = next;
				ctx.actions.updateData(next);
			}}
			onSwitchAgent={(target) => {
				const fromLabel = target.fromLabel ?? data.agent?.id ?? "Agent";
				latest.current = switchedChatPaneData(latest.current, {
					...target,
					fromLabel,
					note:
						target.reason === "usage_limit"
							? t({
									message: `${fromLabel} reached its usage limit, so this chat continues here.`,
								})
							: t({ message: `Continued from the ${fromLabel} chat.` }),
				});
				ctx.actions.updateData(latest.current);
			}}
			onMoved={(move) => {
				// lastMove stays for builds that read only it.
				latest.current = {
					...latest.current,
					lastMove: move,
					moves: withMove(paneMoves(latest.current), move, Date.now()),
				};
				ctx.actions.updateData(latest.current);
			}}
			onMovedByHost={(to, move) => {
				latest.current = followedChatPaneData(
					latest.current,
					to,
					move,
					Date.now(),
				);
				ctx.actions.updateData(latest.current);
			}}
			onOpenAgentChat={({
				presetId,
				configId,
				providerEntryKey,
				label,
				model,
				modeId,
				handoffPrompt,
			}) =>
				ctx.store.getState().addTab({
					panes: [
						{
							kind: "chat-v3",
							titleOverride: label,
							data: {
								terminalId: crypto.randomUUID(),
								sessionId: null,
								agent: { id: presetId, ...(configId ? { configId } : {}) },
								...(providerEntryKey ? { providerEntryKey } : {}),
								...(model ? { chatModelId: model.id } : {}),
								...(modeId ? { chatModeId: modeId } : {}),
								...(handoffPrompt ? { pendingPrompt: handoffPrompt } : {}),
								...(latest.current.agentProfileId
									? { agentProfileId: latest.current.agentProfileId }
									: {}),
							} satisfies ChatPaneData,
						},
					],
				})
			}
			onOpenForkedChat={(fork) => {
				ctx.store.getState().addTab({
					panes: [
						{
							kind: "chat-v3",
							...(ctx.pane.titleOverride
								? { titleOverride: ctx.pane.titleOverride }
								: {}),
							data: forkedChatPaneData(latest.current, fork),
						},
					],
				});
			}}
			onRewound={(prompt) => {
				const { agent, chatModelId, chatEffortId, chatModeId } = latest.current;
				ctx.actions.updateData(
					restartedChatPaneData(latest.current, {
						...(agent ? { agent: freshChatAgent(agent) } : {}),
						...(latest.current.providerEntryKey
							? { providerEntryKey: latest.current.providerEntryKey }
							: {}),
						...(chatModelId ? { chatModelId } : {}),
						...(chatEffortId ? { chatEffortId } : {}),
						...(chatModeId ? { chatModeId } : {}),
						pendingPrompt: prompt,
					}),
				);
			}}
			onModeChange={(chatModeId) => {
				latest.current = { ...latest.current, chatModeId };
				ctx.actions.updateData(latest.current);
			}}
			onSessionCreated={(sessionId, pendingPrompt) =>
				ctx.actions.updateData({
					...latest.current,
					sessionId,
					...(pendingPrompt ? { pendingPrompt } : {}),
				})
			}
			onOpenDiff={openDiff}
			onOpenFile={onOpenFile}
			onOpenPage={openPage}
			onOpenLink={openLink}
			getOpenFilePaths={getOpenFilePaths}
			onOpenHistory={onOpenHistory}
			onNewChat={agentId ? onNewChat : undefined}
			sessionId={data.sessionId}
			terminalId={data.terminalId}
			workspaceId={workspaceId}
		/>
	);
	return (
		<>
			{/* One tree with or without the line above, so a move does not remount the chat. */}
			<div className="flex h-full min-h-0 w-full min-w-0 flex-col">
				<EarlierChats chats={data.earlierChats ?? []} />
				<MoveNotices moves={paneMoves(data)} />
				<div className="min-h-0 flex-1">{acpPane}</div>
			</div>
			<LinkHoverHint hoverLabel={null} hoverPosition={null} clickHint={hint} />
		</>
	);
}
