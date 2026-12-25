import type { ReactNode } from "react";
import { type ChatHost, ChatHostProvider } from "../../components/ChatHost";

const LOADING = { status: "loading" } as const;

/** A host for the package's own tests: plain icons, a light theme, previews that never load. */
export const TEST_CHAT_HOST: ChatHost = {
	localFiles: { pathOf: () => undefined, reveal: () => {} },
	usePluginMentionProvider: () => ({ query: async () => [] }) as never,
	useDictation: () => undefined,
	useAttachmentPreview: () => ({ onAttachmentClick: () => {}, overlay: null }),
	FileIcon: ({ fileName, className }) => (
		<img alt="" className={className} src={`file-icons/${fileName}`} />
	),
	PluginIcon: ({ pluginName, className }) => (
		<img alt="" className={className} src={`plugin-icons/${pluginName}.svg`} />
	),
	PathActionsMenuItems: () => null,
	useGitChanged: () => {},
	useIsDarkTheme: () => false,
	useCodeTheme: () => ({
		viewerStyle: {},
		theme: "pierre-light" as never,
		themeType: "light",
	}),
	pluginIconUrl: (name) => `plugin-icons/${name}.svg`,
	fileIconUrl: (fileName) => `file-icons/${fileName}`,
	linkedContextChip: (data) =>
		data.kind === "linked_pr"
			? { label: `#${data.pr.prNumber}`, serialized: data.pr.url }
			: { label: data.issue.slug, serialized: `@${data.issue.slug}` },
	webUrl: "http://127.0.0.1:4890",
	useOpenInApp: () => () => {},
	useOpenProviderSettings: () => () => {},
	useFindHotkey: () => {},
	githubToneText: {
		neutral: "text-muted-foreground",
		open: "text-green",
		done: "text-violet",
		closed: "text-red",
	},
	images: {
		useSource: () => LOADING,
		GalleryOverlay: () => null,
		resolveCloudUrl: async () => null,
		useAttachmentRead: () => async () => {
			throw new Error("No host in tests");
		},
	},
	useSkillSave: () => null,
	usage: {
		useHostUsageQuota: () => ({ data: undefined }),
		useSetDefaultUsageAccount: () => ({
			isPending: false,
			mutateAsync: async () => {},
		}),
	},
	useOpenAgentSignIn: () => () => {},
	usePromptSuggestionQuery: () => async () => ({ suggestion: null }),
	subagents: {
		useOpenedId: () => null,
		open: () => {},
		setPath: () => {},
	},
	drafts: { prependToDraft: () => {} },
	SessionComposer: () => null,
	useWorkspaceHostUrl: () => null,
	usePluginMentionOptions: () => [],
	useChatPromptSuggestionsEnabled: () => false,
	useTurnSnapshotsEnabled: () => false,
	useChatLook: () => false,
	useWorktreePath: () => undefined,
	recordFeatureEvent: () => {},
	useRecordFeatureEventOnce: () => {},
	previews: {
		useWebsitePreview: () => LOADING,
		useGithubWorkItem: () => LOADING,
		useSlackLinkPreview: () => LOADING,
		useChatSource: () => ({
			status: "loading",
			hostUrl: null,
			transport: null,
		}),
	},
};

export function TestChatHostProvider({ children }: { children: ReactNode }) {
	return <ChatHostProvider host={TEST_CHAT_HOST}>{children}</ChatHostProvider>;
}
