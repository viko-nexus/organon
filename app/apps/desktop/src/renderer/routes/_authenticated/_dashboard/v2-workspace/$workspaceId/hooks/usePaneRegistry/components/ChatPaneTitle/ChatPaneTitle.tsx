import { Trans, useLingui } from "@lingui/react/macro";
import type { RendererContext, WorkspaceStore } from "@organon/panes";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { cn } from "@organon/ui/utils";
import { useWorkspaceClient } from "@organon/workspace-client";
import {
	ArrowLeft,
	ChevronDown,
	Pencil,
	Plus,
	Search,
	SlidersHorizontal,
} from "lucide-react";
import {
	type MouseEvent,
	type ReactNode,
	useEffect,
	useRef,
	useState,
} from "react";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { RenameDialog } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/components/RenameDialog";
import type {
	ChatPaneData,
	PaneViewerData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { freshChatAgent } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/freshChatAgent";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useChatLook } from "renderer/stores/chat-look";
import type { StoreApi } from "zustand/vanilla";
import type { SurfaceForkSource } from "../../hooks/useSurfaceFork";
import { useSurfaceForkSource } from "../../hooks/useSurfaceForkSource";
import {
	type SubagentCrumb,
	useChatSubagentStore,
} from "../../stores/chatSubagentStore";
import { onOpenChatHistory } from "../../utils/chatHistoryOpen";
import { ForkMenuItems } from "../ForkMenuItems";
import { StopHeaderEvents } from "../StopHeaderEvents";
import { UsageWarningDot } from "../UsageWarningDot";
import { AgentChatMenuItems } from "./components/AgentChatMenuItems";
import { AgentSettingsSheet } from "./components/AgentSettingsSheet";
import { ChatHeaderActions } from "./components/ChatHeaderActions";
import { ChatHistoryPicker } from "./components/ChatHistoryPicker";
import { RecentChatsMenuItems } from "./components/RecentChatsMenuItems";
import { SubagentBreadcrumb } from "./components/SubagentBreadcrumb";
import { useForkChatIntoChat } from "./hooks/useForkChatIntoChat";
import { agentChatPane } from "./utils/agentChatPane";
import { chatPaneTitleText } from "./utils/chatPaneTitleText";

const NO_PATH: readonly SubagentCrumb[] = [];

type AfterMenuClose = "history" | "rename" | "agent";

function stopHeaderClick(event: MouseEvent) {
	event.stopPropagation();
}

export function ChatPaneTitle({
	context,
	workspaceId,
	linkedStores,
	providerLabel,
	icon,
	onForkIntoOtherSurface,
}: {
	context: RendererContext<PaneViewerData>;
	workspaceId: string;
	linkedStores?: StoreApi<WorkspaceStore<PaneViewerData>>[];
	providerLabel?: string;
	icon: ReactNode;
	onForkIntoOtherSurface: (source: SurfaceForkSource) => void;
}) {
	const { t } = useLingui();
	const data = context.pane.data as ChatPaneData;
	const chatKey = data.terminalId;
	const paneId = context.pane.id;
	const chatName = context.pane.titleOverride ?? data.chatTitle;
	const chatLook = useChatLook("header");
	const { text: title, tooltip } = chatPaneTitleText({
		chatLook,
		chatName,
		fallback: t({ message: "Chat" }),
		providerLabel,
	});
	const path = useChatSubagentStore((state) => state.paths[chatKey] ?? NO_PATH);
	const openSubagent = useChatSubagentStore((state) => state.open);
	const [menuOpen, setMenuOpen] = useState(false);
	const [historyOpen, setHistoryOpen] = useState(false);
	const [renaming, setRenaming] = useState(false);
	const [agentSettingsOpen, setAgentSettingsOpen] = useState(false);
	const { hostUrl } = useWorkspaceClient();
	const { data: agentConfigs } = useV2AgentConfigs(hostUrl);
	// The menu's focus return would close a popover opened from it, so the
	// history search waits for the menu to close; rename follows the same path.
	const afterMenuClose = useRef<AfterMenuClose | null>(null);
	const forkSource = useSurfaceForkSource(workspaceId, { kind: "chat", data });
	const forkIntoChat = useForkChatIntoChat(context, workspaceId);
	const agentId = data.agent?.id;
	const agentConfigId = data.agent?.configId;

	useEffect(
		() => onOpenChatHistory(paneId, () => setHistoryOpen(true)),
		[paneId],
	);

	const newChat = () => {
		if (!agentId) return;
		context.store.getState().addTab({
			panes: [
				{
					kind: "chat-v3",
					data: {
						terminalId: crypto.randomUUID(),
						sessionId: null,
						agent: freshChatAgent({ id: agentId, configId: agentConfigId }),
						...(data.agentProfileId
							? { agentProfileId: data.agentProfileId }
							: {}),
					} satisfies ChatPaneData,
				},
			],
		});
	};

	const openAgentChat = (profile: AgentProfile) => {
		const current = freshChatAgent(data.agent);
		if (!current) return;
		const { titleOverride, data: paneData } = agentChatPane(
			profile,
			agentConfigs ?? [],
			current,
		);
		context.store.getState().addTab({
			panes: [{ kind: "chat-v3", titleOverride, data: paneData }],
		});
	};

	const rename = (name: string) => {
		const trimmed = name.trim();
		if (trimmed) {
			context.actions.setTitle(trimmed);
			return;
		}
		context.store.getState().setPaneTitleOverride({
			tabId: context.tab.id,
			paneId,
			titleOverride: undefined,
		});
	};

	const trigger = (
		<DropdownMenuTrigger asChild>
			<button
				type="button"
				title={tooltip}
				className={cn(
					"flex min-w-0 items-center gap-1 rounded px-1 py-0.5 text-xs transition-colors hover:bg-muted hover:text-foreground",
					path.length > 0 && "shrink-0",
					context.isActive && path.length === 0
						? "text-foreground"
						: "text-muted-foreground",
				)}
				onClick={stopHeaderClick}
			>
				<span className="shrink-0 text-muted-foreground">{icon}</span>
				<span className="truncate">{title}</span>
				<ChevronDown className="size-3 shrink-0 opacity-60" />
				<UsageWarningDot workspaceId={workspaceId} terminalId={chatKey} />
			</button>
		</DropdownMenuTrigger>
	);

	return (
		<>
			<ChatHistoryPicker
				current={data}
				workspaceId={workspaceId}
				store={context.store}
				linkedStores={linkedStores}
				open={historyOpen}
				onOpenChange={setHistoryOpen}
			>
				<DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
					{path.length > 0 ? (
						<SubagentBreadcrumb
							onSelect={(id) => openSubagent(chatKey, id)}
							path={path}
							root={trigger}
						/>
					) : (
						trigger
					)}
					<StopHeaderEvents>
						<DropdownMenuContent
							align="start"
							className="w-72"
							onCloseAutoFocus={(event) => {
								const next = afterMenuClose.current;
								if (!next) return;
								afterMenuClose.current = null;
								event.preventDefault();
								if (next === "history") setHistoryOpen(true);
								else if (next === "agent") setAgentSettingsOpen(true);
								else setRenaming(true);
							}}
						>
							{chatName && (
								<DropdownMenuLabel
									className="max-w-full truncate font-normal text-xs text-muted-foreground"
									title={chatName}
								>
									{chatName}
								</DropdownMenuLabel>
							)}
							{path.length > 0 && (
								<>
									<DropdownMenuItem
										onSelect={() => openSubagent(chatKey, null)}
									>
										<ArrowLeft />
										<Trans>Back to main chat</Trans>
									</DropdownMenuItem>
									<DropdownMenuSeparator />
								</>
							)}
							{agentId && (
								<DropdownMenuItem onSelect={newChat}>
									<Plus />
									<Trans>New chat</Trans>
								</DropdownMenuItem>
							)}
							{data.agentProfileId && (
								<DropdownMenuItem
									onSelect={() => {
										afterMenuClose.current = "agent";
									}}
								>
									<SlidersHorizontal />
									<Trans>Agent settings</Trans>
								</DropdownMenuItem>
							)}
							<DropdownMenuItem
								onSelect={() => {
									afterMenuClose.current = "rename";
								}}
							>
								<Pencil />
								<Trans>Rename chat</Trans>
							</DropdownMenuItem>
							{agentId && (
								<AgentChatMenuItems
									disabled={!agentConfigs}
									hostUrl={hostUrl}
									onSelect={openAgentChat}
								/>
							)}
							<DropdownMenuSeparator />
							<RecentChatsMenuItems
								current={data}
								workspaceId={workspaceId}
								store={context.store}
								linkedStores={linkedStores}
								enabled={menuOpen}
							/>
							<DropdownMenuItem
								onSelect={() => {
									afterMenuClose.current = "history";
								}}
							>
								<Search />
								<Trans>Search all chats…</Trans>
							</DropdownMenuItem>
							{(forkSource || forkIntoChat) && (
								<>
									<DropdownMenuSeparator />
									<ForkMenuItems
										onForkIntoCli={
											forkSource
												? () => onForkIntoOtherSurface(forkSource)
												: undefined
										}
										onForkIntoChat={forkIntoChat}
									/>
								</>
							)}
						</DropdownMenuContent>
					</StopHeaderEvents>
				</DropdownMenu>
			</ChatHistoryPicker>
			<ChatHeaderActions
				onNewChat={agentId ? newChat : undefined}
				onOpenHistory={() => setHistoryOpen(true)}
			/>
			{data.agentProfileId && (
				<StopHeaderEvents>
					<AgentSettingsSheet
						agentId={data.agentProfileId}
						hostUrl={hostUrl}
						open={agentSettingsOpen}
						onOpenChange={setAgentSettingsOpen}
					/>
				</StopHeaderEvents>
			)}
			{renaming && (
				<StopHeaderEvents>
					<RenameDialog
						name={chatName ?? ""}
						title={t({ message: "Rename chat" })}
						description={t({
							message: "Leave it empty to go back to the default name.",
						})}
						inputLabel={t({ message: "Chat name" })}
						onClose={() => setRenaming(false)}
						onSubmit={rename}
					/>
				</StopHeaderEvents>
			)}
		</>
	);
}
