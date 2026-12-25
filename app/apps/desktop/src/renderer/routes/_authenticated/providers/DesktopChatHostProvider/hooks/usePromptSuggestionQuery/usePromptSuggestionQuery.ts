import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { workspaceTrpc } from "@organon/workspace-client";

/** The workspace host's next-prompt suggestion call. */
export const usePromptSuggestionQuery: ChatHost["usePromptSuggestionQuery"] =
	() => workspaceTrpc.promptSuggestions.next.useMutation().mutateAsync;
