import { useLingui } from "@lingui/react/macro";
import { useChatHost } from "@organon/chat-ui/ChatHost";
import type {
	ComposerMentionEntry,
	ComposerMentionProvider,
} from "@organon/chat-ui/PromptInput";
import { fileMentionChip } from "@organon/chat-ui/utils/fileMentionChip";
import { toast } from "@organon/ui/sonner";
import { workspaceTrpc } from "@organon/workspace-client";
import { useCallback, useMemo } from "react";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { FileIcon } from "renderer/lib/fileIcons";
import type { AgentTarget } from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";
import { CommentComposer } from "renderer/routes/_authenticated/_dashboard/components/CommentComposer";
import { useSendAttachments } from "../../hooks/useSendAttachments";
import { AttachmentLimitError } from "../../utils/sendAttachmentsToWorkspace";
import { shellEscapePaths } from "../TerminalPane/utils";

export type {
	AgentSessionPlacement,
	AgentTarget,
} from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";

interface AgentCommentComposerProps {
	workspaceId: string;
	preferredTerminalId?: string;
	/** Short description of what the comment is anchored to ("Lines 3–7",
	 *  a selected element, …), shown in the composer header. */
	contextLabel: string;
	placeholder?: string;
	submitLabel?: string;
	onCancel: () => void;
	onSubmit: (input: {
		comment: string;
		target: AgentTarget;
	}) => void | Promise<void>;
}

/**
 * The diff pane's comment for an agent, on the workspace's own sessions. In the shared
 * composer it mentions the worktree's files and attaches files into the worktree.
 */
export function AgentCommentComposer(props: AgentCommentComposerProps) {
	const { workspaceId } = props;
	const { t } = useLingui();
	const hostUrl = useWorkspaceHostUrl(workspaceId);
	const chatHost = useChatHost();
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
							fileMentionChip(file.relativePath, undefined, chatHost),
						),
				}),
			);
		},
		[trpcUtils, workspaceId, chatHost],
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
	const attachFiles = useCallback(
		async (files: File[]) => {
			try {
				return shellEscapePaths(await sendAttachments(files));
			} catch (error) {
				// Same message as the terminal's rich input.
				toast.error(
					error instanceof AttachmentLimitError
						? error.message
						: files.length === 1
							? "Failed to attach the file"
							: "Failed to attach the files",
				);
				throw error;
			}
		},
		[sendAttachments],
	);

	return (
		<CommentComposer
			{...props}
			hostUrl={hostUrl}
			className="diff-comment"
			shortcutHint
			mentionProviders={mentionProviders}
			attachFiles={attachFiles}
		/>
	);
}
