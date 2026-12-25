import { type ChatHost, ChatHostProvider } from "@organon/chat-ui/ChatHost";
import type { ReactNode } from "react";
import { useIsDarkTheme } from "renderer/assets/app-icons/preset-icons";
import { getPluginIconUrl } from "renderer/components/PluginIcon";
import { env } from "renderer/env.renderer";
import { FileIcon } from "renderer/lib/fileIcons";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { PR_STATE_INK_CLASS_NAME } from "renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestStateGlyph";
import {
	PR_GREEN_TEXT_CLASS_NAME,
	PR_RED_TEXT_CLASS_NAME,
} from "renderer/routes/_authenticated/_dashboard/pull-requests/components/pull-request-colors";
import { useAttachmentPreview } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useAttachmentPreview";
import { useComposerDictation } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useComposerDictation";
import { usePluginMentionProvider } from "renderer/routes/_authenticated/components/AgentComposer/hooks/usePluginMentionProvider";
import { ChatImageGalleryOverlay } from "./components/ChatImageGalleryOverlay";
import { useChatImageSource } from "./hooks/useChatImageSource";
import { useChatSource } from "./hooks/useChatSource";
import { useCodeTheme } from "./hooks/useCodeTheme";
import { useGithubWorkItem } from "./hooks/useGithubWorkItem";
import { useOpenInApp } from "./hooks/useOpenInApp";
import { useSkillSave } from "./hooks/useSkillSave";
import { useSlackLinkPreview } from "./hooks/useSlackLinkPreview";
import { useWebsitePreview } from "./hooks/useWebsitePreview";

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
	FileIcon,
	useIsDarkTheme,
	useCodeTheme,
	pluginIconUrl: getPluginIconUrl,
	webUrl: env.NEXT_PUBLIC_WEB_URL,
	useOpenInApp,
	githubToneText: {
		neutral: "text-muted-foreground",
		open: PR_GREEN_TEXT_CLASS_NAME,
		done: PR_STATE_INK_CLASS_NAME.merged,
		closed: PR_RED_TEXT_CLASS_NAME,
	},
	images: {
		useSource: useChatImageSource,
		GalleryOverlay: ChatImageGalleryOverlay,
	},
	useSkillSave,
	previews: {
		useWebsitePreview,
		useGithubWorkItem,
		useSlackLinkPreview,
		useChatSource,
	},
};

/** The desktop's services for the chat components of `@organon/chat-ui`. */
export function DesktopChatHostProvider({ children }: { children: ReactNode }) {
	return (
		<ChatHostProvider host={DESKTOP_CHAT_HOST}>{children}</ChatHostProvider>
	);
}
