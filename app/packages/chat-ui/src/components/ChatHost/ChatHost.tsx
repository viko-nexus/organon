import type { ChatTransport } from "@organon/chat/client";
import type { LearnedSkill } from "@organon/chat/protocol";
import type {
	FeatureEventData,
	FeatureEventName,
} from "@organon/shared/feature-events";
import type { DiffsThemeNames } from "@pierre/diffs/react";
import {
	type ComponentType,
	type CSSProperties,
	createContext,
	type ReactNode,
	useContext,
} from "react";
import type { GithubWorkItemLink } from "../../utils/githubWorkItem";
import type { GithubWorkItemTone } from "../../utils/githubWorkItemTone";
import type { LinkedContextChipData } from "../../utils/linkedContext";
import type { OrganonAppLink } from "../../utils/organonAppLink";
import type { ComposerProps } from "../ChatComposer";
import type { GithubWorkItemLoad } from "../GithubWorkItemHoverCard/components/GithubWorkItemCard";
import type {
	ComposerChip,
	ComposerDraft,
	ComposerMentionProvider,
	PromptInputAttachment,
	PromptInputDictation,
	PromptInputLocalFiles,
} from "../PromptInput";
import type { UsageAccount } from "../SessionView/components/UsageLimitNotice";
import type { HostAttachmentRead } from "../Transcript/hooks/useAttachmentSource";
import type { PluginMentionOption } from "../Transcript/providers/TranscriptPluginsProvider";
import type { GalleryImage } from "../Transcript/utils/galleryImages";
import type { WebsitePreviewLoad } from "../WebsiteHoverCard/components/WebsitePreviewCard";

/** The app's services the chat components use, which a package cannot import itself. */
export interface ChatHost {
	localFiles: PromptInputLocalFiles;
	/** The plugin mentions every composer offers first. */
	usePluginMentionProvider: () => ComposerMentionProvider;
	/** Voice input, when the app offers it. */
	useDictation: () => PromptInputDictation | undefined;
	/** Opens a pending image; `overlay` is rendered next to the composer. */
	useAttachmentPreview: () => {
		onAttachmentClick: (
			attachment: PromptInputAttachment,
			attachments: readonly PromptInputAttachment[],
		) => void;
		overlay: ReactNode;
	};
	FileIcon: ComponentType<{
		fileName: string;
		className?: string;
		isDirectory?: boolean;
	}>;
	/** The app's copy and reveal items for a file's context or dropdown menu. */
	PathActionsMenuItems: ComponentType<{
		absolutePath: string;
		relativePath?: string;
		menuType?: "context" | "dropdown";
	}>;
	/**
	 * Calls `onChange` on the workspace's git changes; `paths` is absent for a
	 * broad change such as a commit or checkout.
	 */
	useGitChanged: (
		workspaceId: string,
		onChange: (event: { paths?: string[] }) => void,
		enabled: boolean,
	) => void;
	/** A plugin's icon, with the app's own fallback when its image fails. */
	PluginIcon: ComponentType<{ pluginName: string; className?: string }>;
	useIsDarkTheme: () => boolean;
	/** The app's code highlighter theme, as the diff card and file viewer use it. */
	useCodeTheme: (fontSize: number) => {
		viewerStyle: CSSProperties;
		theme: DiffsThemeNames;
		themeType: "light" | "dark";
	};
	pluginIconUrl: (name: string, isDark: boolean) => string | undefined;
	fileIconUrl: (fileName: string) => string;
	/** A linked issue or pull request as a chip, with the app's state icon. */
	linkedContextChip: (
		data: LinkedContextChipData,
		isDark: boolean,
	) => ComposerChip;
	/** The app's own web origin, whose links open inside the app. */
	webUrl: string;
	/**
	 * Binds the app's find-in-chat shortcut to `show` while the pane is
	 * active, unless `ignoreEventWhen` says the key belongs to another find.
	 */
	useFindHotkey: (
		show: () => void,
		options: {
			isActive: boolean;
			ignoreEventWhen: (event: KeyboardEvent) => boolean;
		},
	) => void;
	/** Opens Settings › Providers, where usage limits are managed. */
	useOpenProviderSettings: () => () => void;
	/** Opens a link to a page of the app itself. */
	useOpenInApp: () => (link: Exclude<OrganonAppLink, { kind: "task" }>) => void;
	/** Text colour of a GitHub pull request or issue state. */
	githubToneText: Record<GithubWorkItemTone, string>;
	/** Transcript images: their bytes, and the overlay that steps through them. */
	images: {
		useSource: (
			image: { path: string; mimeType: string } | null,
			options: { full: boolean },
		) => ChatImageSource;
		GalleryOverlay: ComponentType<ChatImageGalleryOverlayProps>;
		/** A signed URL for a cloud attachment, or null when it is gone. */
		resolveCloudUrl: (fileId: string) => Promise<string | null>;
		/** Reads a host attachment's bytes through the workspace's host. */
		useAttachmentRead: () => HostAttachmentRead;
	};
	/**
	 * Saves the skill a chat notice offers, or `null` while the workspace's
	 * host is not known yet.
	 */
	useSkillSave: (
		workspaceId: string | null,
	) => ((sessionId: string, itemId: string) => Promise<LearnedSkill>) | null;
	/** The host's logins with their quota windows, and the default login for new chats. */
	usage: {
		useHostUsageQuota: (hostUrl: string | null) => {
			data: readonly UsageAccount[] | undefined;
		};
		useSetDefaultUsageAccount: (hostUrl: string | null) => {
			isPending: boolean;
			mutateAsync: (input: {
				agent: "claude" | "codex";
				selection: string | null;
			}) => Promise<unknown>;
		};
	};
	/** Opens Settings › Agent accounts, where an agent signs in again. */
	useOpenAgentSignIn: () => () => void;
	/** Asks the workspace's host for a likely next prompt after a reply. */
	usePromptSuggestionQuery: () => (input: {
		agent: string;
		userMessage: string;
		agentMessage: string;
	}) => Promise<{ suggestion: string | null }>;
	/** Which subagent each chat shows, and the path to it for the pane title. */
	subagents: {
		useOpenedId: (chatKey: string) => string | null;
		open: (chatKey: string, itemId: string | null) => void;
		setPath: (chatKey: string, path: readonly SubagentCrumb[]) => void;
	};
	/** The app's saved composer drafts. */
	drafts: {
		/** Puts prompts that were never sent back in front of the draft. */
		prependToDraft: (
			draftKey: string,
			drafts: readonly ComposerDraft[],
			persisted?: boolean,
		) => void;
	};
	/** The app's composer for a chat session, with its attachments, commands and pickers. */
	SessionComposer: ComponentType<ComposerProps>;
	/** The URL of the host that runs `workspaceId`, once it is known. */
	useWorkspaceHostUrl: (workspaceId: string) => string | null;
	/** The plugins a chat can mention, for the transcript's plugin chips. */
	usePluginMentionOptions: () => PluginMentionOption[];
	/** Whether the user turned on next-prompt suggestions. */
	useChatPromptSuggestionsEnabled: () => boolean;
	/** The app's setting for snapshotting the worktree on each chat turn. */
	useTurnSnapshotsEnabled: () => boolean;
	/** Whether `part` of the chat has the VS Code look turned on (phase 23 step 4). */
	useChatLook: (part: "header" | "messages" | "tools" | "composer") => boolean;
	/** The checkout folder of `workspaceId`, once it is known. */
	useWorktreePath: (workspaceId: string) => string | undefined;
	/** Records a feature event for the app's own tracking. */
	recordFeatureEvent: (
		event: FeatureEventName,
		data?: FeatureEventData,
	) => void;
	/** Records `event` once per distinct non-null `key` in this window. */
	useRecordFeatureEventOnce: (
		key: string | null,
		event: FeatureEventName,
		data: FeatureEventData,
	) => void;
	/** What a link's hover card shows. */
	previews: {
		useWebsitePreview: (
			url: string,
			options: { active: boolean; workspaceId: string | undefined },
		) => WebsitePreviewLoad;
		/** The host asks GitHub, so the card usually opens already filled. */
		useGithubWorkItem: (
			link: GithubWorkItemLink,
			options: { enabled: boolean },
		) => GithubWorkItemLoad;
		useSlackLinkPreview: (
			url: string,
			options: { enabled: boolean },
		) => WebsitePreviewLoad;
		/** The chat API of the host that has `workspaceId`, once it is known. */
		useChatSource: (workspaceId: string) => {
			status: "loading" | "not-found" | "local-starting" | "ready";
			hostUrl: string | null;
			transport: ChatTransport | null;
		};
	};
}

export type SubagentCrumb = { id: string; title: string };

export type ChatImageSource =
	| { status: "loading" }
	| { status: "error" }
	| { status: "too-large" }
	| { status: "ready"; src: string };

export interface ChatImageGalleryOverlayProps {
	image: GalleryImage;
	previous: GalleryImage | undefined;
	next: GalleryImage | undefined;
	open: boolean;
	position: { index: number; total: number };
	onClose: () => void;
	onPrevious: () => void;
	onNext: () => void;
	focusOnClose: () => HTMLElement | null | undefined;
}

const ChatHostContext = createContext<ChatHost | null>(null);

export function ChatHostProvider({
	host,
	children,
}: {
	host: ChatHost;
	children: ReactNode;
}) {
	return (
		<ChatHostContext.Provider value={host}>{children}</ChatHostContext.Provider>
	);
}

export function useChatHost(): ChatHost {
	const host = useContext(ChatHostContext);
	if (!host)
		throw new Error("A chat component was rendered outside ChatHostProvider.");
	return host;
}
