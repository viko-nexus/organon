import { createContext, type ReactNode, useContext } from "react";
import type {
	ComposerMentionProvider,
	PromptInputAttachment,
	PromptInputDictation,
	PromptInputLocalFiles,
} from "../PromptInput";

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
