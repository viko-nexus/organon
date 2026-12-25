import { Trans, useLingui } from "@lingui/react/macro";
import { ChatComposer } from "@organon/chat-ui/ChatComposer";
import { useChatHost } from "@organon/chat-ui/ChatHost";
import type {
	ComposerDraft,
	ComposerDraftSegment,
	ComposerMentionEntry,
	ComposerMentionProvider,
	PromptInputHandle,
	PromptInputSubmitPayload,
} from "@organon/chat-ui/PromptInput";
import { toast } from "@organon/ui/sonner";
import { cn } from "@organon/ui/utils";
import { workspaceTrpc } from "@organon/workspace-client";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useSendToTerminalAgent } from "renderer/hooks/host-service/useSendToTerminalAgent";
import { usePluginMentionOptions } from "renderer/hooks/usePluginMentionOptions";
import { useHotkeyDisplay } from "renderer/hotkeys";
import { FileIcon } from "renderer/lib/fileIcons";
import { terminalRuntimeRegistry } from "renderer/lib/terminal/terminal-runtime-registry";
import { useSendAttachments } from "../../../../../../hooks/useSendAttachments";
import { AttachmentLimitError } from "../../../../../../utils/sendAttachmentsToWorkspace";
import { TerminalPaneIcon } from "../../../TerminalPaneIcon";
import { prepareTerminalSubmission } from "../../prepareTerminalSubmission";
import { terminalFileMention } from "./utils/terminalFileMention";

interface TerminalChatInputProps {
	workspaceId: string;
	terminalId: string;
	terminalInstanceId: string;
	isOpen: boolean;
	onClose: () => void;
}

/**
 * Unsent drafts keyed by terminalId, so a draft survives the pane being re-pointed at another
 * terminal and comes back when the user returns. A draft is a few segments; the map lives as
 * long as the window, as the rich input's did.
 */
const draftsByTerminalId = new Map<string, ComposerDraftSegment[]>();

const sameDraft = (a?: ComposerDraft, b?: ComposerDraft) =>
	a?.attachments === b?.attachments &&
	JSON.stringify(a?.segments) === JSON.stringify(b?.segments);

/**
 * The terminal's rich input on the shared chat composer: what is sent goes into the running
 * agent's PTY. Enter sends, Esc closes, files are written into the worktree first, and a long
 * paste stays text, since the terminal may be a plain shell.
 */
export function TerminalChatInput({
	workspaceId,
	terminalId,
	terminalInstanceId,
	isOpen,
	onClose,
}: TerminalChatInputProps) {
	const { t } = useLingui();
	const hotkeyText = useHotkeyDisplay("TOGGLE_TERMINAL_RICH_INPUT").text;
	const { send: sendToTerminalAgent } = useSendToTerminalAgent();
	const chatHost = useChatHost();
	const pluginMentions = usePluginMentionOptions();
	const pluginNames = useMemo(
		() => pluginMentions.map((plugin) => plugin.name),
		[pluginMentions],
	);
	const composerRef = useRef<PromptInputHandle>(null);
	const [sending, setSending] = useState(false);
	const draftRef = useRef<ComposerDraft>(undefined);
	const [initialDraft] = useState(() => {
		const segments = draftsByTerminalId.get(terminalId);
		return segments ? { segments, attachments: [] } : undefined;
	});

	const trpcUtils = workspaceTrpc.useUtils();
	const searchFiles = useCallback(
		async (query: string) => {
			if (!query.trim()) return [];
			const { matches } = await trpcUtils.filesystem.searchFiles
				.fetch({ workspaceId, query, includeHidden: false, limit: 20 })
				.catch(() => ({ matches: [] }));
			return matches.map(
				(file): ComposerMentionEntry => ({
					id: file.absolutePath,
					label: file.name,
					description: file.relativePath,
					icon: <FileIcon className="size-4" fileName={file.name} />,
					select: (ctx) =>
						ctx.insertChip(
							terminalFileMention(file.relativePath, chatHost, pluginNames),
						),
				}),
			);
		},
		[trpcUtils, workspaceId, chatHost, pluginNames],
	);
	const mentionProviders = useMemo<ComposerMentionProvider[]>(
		() => [
			{
				id: "files",
				title: t({ message: "Files" }),
				priority: 1,
				source: {
					kind: "search",
					search: searchFiles,
					emptyState: t({ message: "Type to search files..." }),
				},
			},
		],
		[t, searchFiles],
	);

	const sendAttachments = useSendAttachments(workspaceId);
	const send = async (
		{ text, files }: PromptInputSubmitPayload,
		sentDraft: ComposerDraft | undefined,
	) => {
		// Write attachments into the worktree first: the prompt names them by path, so it must
		// not reach the PTY before they exist. A failure keeps the draft and the files.
		let attachmentPaths: string[] = [];
		if (files.length > 0) {
			try {
				attachmentPaths = await sendAttachments(files);
			} catch (error) {
				console.error("[TerminalChatInput] attachment upload failed", error);
				toast.error(
					error instanceof AttachmentLimitError
						? error.message
						: files.length === 1
							? "Failed to attach the file"
							: "Failed to attach the files",
				);
				return;
			}
		}
		const prompt = prepareTerminalSubmission(text, attachmentPaths);
		if (prompt === null) return;
		try {
			await sendToTerminalAgent({
				workspaceId,
				terminalId,
				text: prompt,
				submit: true,
			});
		} catch {
			// The hook shows the error; the draft stays for a retry.
			return;
		}
		terminalRuntimeRegistry.scrollToBottom(terminalId, terminalInstanceId);
		// Text typed while the send ran stays, with what was sent.
		if (sameDraft(sentDraft, draftRef.current)) composerRef.current?.clear();
	};

	// Focus on open. The panel can open before the editor takes focus, so retry across frames
	// until focus is inside the panel.
	const rootRef = useRef<HTMLDivElement | null>(null);
	useEffect(() => {
		if (!isOpen) return;
		let cancelled = false;
		const attempt = (triesLeft: number) => {
			if (cancelled || triesLeft <= 0) return;
			composerRef.current?.focus();
			requestAnimationFrame(() => {
				if (cancelled) return;
				if (rootRef.current?.contains(document.activeElement)) return;
				attempt(triesLeft - 1);
			});
		};
		attempt(30);
		return () => {
			cancelled = true;
		};
	}, [isOpen]);

	return (
		// Docked below the terminal, as the rich input is: opening adds layout height, so the
		// terminal refits instead of being covered.
		<div
			className={cn(
				"grid shrink-0 transition-[grid-template-rows] duration-150 ease-out",
				isOpen ? "grid-rows-[1fr]" : "grid-rows-[0fr]",
			)}
		>
			<div
				ref={rootRef}
				inert={!isOpen || undefined}
				className={cn(
					"min-h-0 overflow-hidden transition-opacity duration-150 ease-out",
					isOpen ? "opacity-100" : "pointer-events-none opacity-0",
				)}
			>
				{/* biome-ignore lint/a11y/noStaticElementInteractions: Esc from inside the composer closes the panel */}
				<div
					className="relative mx-auto w-full max-w-[680px] pt-2"
					onKeyDown={(e) => {
						// A menu that handled Escape keeps the panel open.
						if (e.key === "Escape" && !e.defaultPrevented) {
							e.stopPropagation();
							onClose();
						}
					}}
				>
					{hotkeyText !== "Unassigned" && (
						<span className="pointer-events-none absolute top-5 right-3 z-10 text-xs text-muted-foreground/50">
							<Trans>{hotkeyText} to hide</Trans>
						</span>
					)}
					<ChatComposer
						ref={composerRef}
						dictation={null}
						pasteAsAttachment={false}
						mentionProviders={mentionProviders}
						placeholder={t({ message: "Ask to make changes" })}
						pending={sending}
						draft={initialDraft}
						onDraftChange={(draft) => {
							draftRef.current = draft;
							if (draft.segments.length > 0)
								draftsByTerminalId.set(terminalId, draft.segments);
							else draftsByTerminalId.delete(terminalId);
						}}
						toolbar={
							<span className="flex items-center pl-1">
								<TerminalPaneIcon
									workspaceId={workspaceId}
									terminalId={terminalId}
								/>
							</span>
						}
						onSubmit={(payload) => {
							if (sending) return false;
							setSending(true);
							void send(payload, draftRef.current).finally(() =>
								setSending(false),
							);
							// Cleared on a send that works; a failure keeps the draft.
							return false;
						}}
					/>
				</div>
			</div>
		</div>
	);
}
