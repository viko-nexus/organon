import { type ChatHost, ChatHostProvider } from "@organon/chat-ui/ChatHost";
import { createCloudUrlResolver } from "@organon/chat-ui/utils/attachmentSource";
import type { ReactNode } from "react";
import { useIsDarkTheme } from "renderer/assets/app-icons/preset-icons";
import { getPluginIconUrl, PluginIcon } from "renderer/components/PluginIcon";
import { env } from "renderer/env.renderer";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { usePluginMentionOptions } from "renderer/hooks/usePluginMentionOptions";
import { useV2UserPreferences } from "renderer/hooks/useV2UserPreferences";
import { apiTrpcClient } from "renderer/lib/api-trpc-client";
import {
	recordFeatureEvent,
	useRecordFeatureEventOnce,
} from "renderer/lib/feature-events";
import { FileIcon, getFileIcon } from "renderer/lib/fileIcons";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { PR_STATE_INK_CLASS_NAME } from "renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestStateGlyph";
import {
	PR_GREEN_TEXT_CLASS_NAME,
	PR_RED_TEXT_CLASS_NAME,
} from "renderer/routes/_authenticated/_dashboard/pull-requests/components/pull-request-colors";
import { useSetDefaultUsageAccount } from "renderer/routes/_authenticated/_dashboard/usage/hooks/useSetDefaultUsageAccount";
import { PathActionsMenuItems } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/components/PathActionsMenuItems";
import { Composer } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatSession/components/Composer";
import { prependToDraft } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/ChatSession/components/Composer/hooks/useComposerDraft";
import { useChatSubagentStore } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/stores/chatSubagentStore";
import { useAttachmentPreview } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useAttachmentPreview";
import { useComposerDictation } from "renderer/routes/_authenticated/components/AgentComposer/hooks/useComposerDictation";
import { usePluginMentionProvider } from "renderer/routes/_authenticated/components/AgentComposer/hooks/usePluginMentionProvider";
import { linkedContextChip } from "renderer/routes/_authenticated/components/AgentComposer/utils/linkedContextChips";
import { useChatLook } from "renderer/stores/chat-look";
import { useChatTurnSnapshotsEnabled } from "renderer/stores/chat-turn-snapshots";
import { ChatImageGalleryOverlay } from "./components/ChatImageGalleryOverlay";
import { useAttachmentRead } from "./hooks/useAttachmentRead";
import { useChatImageSource } from "./hooks/useChatImageSource";
import { useChatSource } from "./hooks/useChatSource";
import { useCodeTheme } from "./hooks/useCodeTheme";
import { useFindHotkey } from "./hooks/useFindHotkey";
import { useGitChanged } from "./hooks/useGitChanged";
import { useGithubWorkItem } from "./hooks/useGithubWorkItem";
import { useOpenAgentSignIn } from "./hooks/useOpenAgentSignIn";
import { useOpenInApp } from "./hooks/useOpenInApp";
import { useOpenProviderSettings } from "./hooks/useOpenProviderSettings";
import { usePromptSuggestionQuery } from "./hooks/usePromptSuggestionQuery";
import { useSkillSave } from "./hooks/useSkillSave";
import { useSlackLinkPreview } from "./hooks/useSlackLinkPreview";
import { useWebsitePreview } from "./hooks/useWebsitePreview";
import { useWorktreePath } from "./hooks/useWorktreePath";

export const DESKTOP_CHAT_HOST: ChatHost = {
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
	PluginIcon,
	PathActionsMenuItems,
	useGitChanged,
	useIsDarkTheme,
	useCodeTheme,
	pluginIconUrl: getPluginIconUrl,
	fileIconUrl: (fileName) => getFileIcon(fileName, false).src,
	linkedContextChip,
	webUrl: env.NEXT_PUBLIC_WEB_URL,
	useOpenInApp,
	useOpenProviderSettings,
	useFindHotkey,
	githubToneText: {
		neutral: "text-muted-foreground",
		open: PR_GREEN_TEXT_CLASS_NAME,
		done: PR_STATE_INK_CLASS_NAME.merged,
		closed: PR_RED_TEXT_CLASS_NAME,
	},
	images: {
		useSource: useChatImageSource,
		GalleryOverlay: ChatImageGalleryOverlay,
		resolveCloudUrl: createCloudUrlResolver((fileIds) =>
			apiTrpcClient.attachment.resolveEach.mutate({ fileIds }),
		),
		useAttachmentRead,
	},
	useSkillSave,
	usage: { useHostUsageQuota, useSetDefaultUsageAccount },
	useOpenAgentSignIn,
	usePromptSuggestionQuery,
	subagents: {
		useOpenedId: (chatKey) =>
			useChatSubagentStore((state) => state.opened[chatKey] ?? null),
		open: (chatKey, itemId) =>
			useChatSubagentStore.getState().open(chatKey, itemId),
		setPath: (chatKey, path) =>
			useChatSubagentStore.getState().setPath(chatKey, path),
	},
	drafts: { prependToDraft },
	SessionComposer: Composer,
	useWorkspaceHostUrl,
	usePluginMentionOptions,
	useChatPromptSuggestionsEnabled: () =>
		useV2UserPreferences().preferences.chatPromptSuggestions,
	useTurnSnapshotsEnabled: useChatTurnSnapshotsEnabled,
	useChatLook,
	useWorktreePath,
	recordFeatureEvent,
	useRecordFeatureEventOnce,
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
