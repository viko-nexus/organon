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
	useIsDarkTheme: () => false,
	useCodeTheme: () => ({
		viewerStyle: {},
		theme: "pierre-light" as never,
		themeType: "light",
	}),
	pluginIconUrl: (name) => `plugin-icons/${name}.svg`,
	webUrl: "http://127.0.0.1:4890",
	useOpenInApp: () => () => {},
	githubToneText: {
		neutral: "text-muted-foreground",
		open: "text-green",
		done: "text-violet",
		closed: "text-red",
	},
	images: { useSource: () => LOADING, GalleryOverlay: () => null },
	useSkillSave: () => null,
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
