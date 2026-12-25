import { type ChatHost, ChatHostProvider } from "@organon/chat-ui/ChatHost";
import type { ReactNode } from "react";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { useAttachmentPreview } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useAttachmentPreview";
import { useComposerDictation } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useComposerDictation";
import { usePluginMentionProvider } from "renderer/routes/_authenticated/components/AgentComposer/hooks/usePluginMentionProvider";

const DESKTOP_CHAT_HOST: ChatHost = {
	localFiles: {
		pathOf: (file) => {
			try {
				return window.webUtils.getPathForFile(file) || undefined;
			} catch {
				return undefined;
			}
		},
		reveal: (path) => {
			void electronTrpcClient.external.openInFinder.mutate(path);
		},
	},
	usePluginMentionProvider,
	useDictation: useComposerDictation,
	useAttachmentPreview,
};

/** The desktop's services for the chat components of `@organon/chat-ui`. */
export function DesktopChatHostProvider({ children }: { children: ReactNode }) {
	return (
		<ChatHostProvider host={DESKTOP_CHAT_HOST}>{children}</ChatHostProvider>
	);
}
