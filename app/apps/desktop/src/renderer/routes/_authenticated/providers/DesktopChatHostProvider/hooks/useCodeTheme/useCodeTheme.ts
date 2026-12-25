import type { ChatHost } from "@organon/chat-ui/ChatHost";
import {
	getDiffsTheme,
	getDiffViewerStyle,
} from "renderer/screens/main/components/WorkspaceView/utils/code-theme";
import { useResolvedTheme } from "renderer/stores/theme";

/** The highlighter theme the diff card and the file viewer use, at `fontSize`. */
export const useCodeTheme: ChatHost["useCodeTheme"] = (fontSize) => {
	const theme = useResolvedTheme();
	return {
		viewerStyle: getDiffViewerStyle(theme, { fontSize }),
		theme: getDiffsTheme(theme),
		themeType: theme.type,
	};
};
