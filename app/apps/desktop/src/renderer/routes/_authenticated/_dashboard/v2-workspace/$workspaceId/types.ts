import type { UserContent } from "@organon/chat/protocol";
import type { WorkspaceStore } from "@organon/panes";
import type { AgentIdentityId } from "@organon/shared/agent-catalog";
import type { StoreApi } from "zustand/vanilla";
export interface FilePosition {
	line: number;
	column?: number;
}

export type OpenFile = (
	path: string,
	openInNewTab?: boolean,
	position?: FilePosition,
) => void;

export interface FilePaneData {
	/** A stable Files surface whose content can be replaced or cleared. */
	persistentFilesView?: boolean;
	pendingPosition?: FilePosition;
	filePath: string;
	mode: "editor" | "diff" | "preview";
	language?: string;
	viewId?: string;
	forceViewId?: string;
}

export interface TerminalPaneData {
	terminalId: string;
	/**
	 * Pane was inserted optimistically; the WS attach creates the session
	 * (`create=1`) instead of a pre-awaited HTTP mutation, which starves under
	 * Chromium's 6-per-origin socket pool. Safe to persist: the host only
	 * honors it when no session row exists at all, so a stale flag can't
	 * clobber a live or exited session.
	 */
	createOnAttach?: boolean;
}

export interface BrowserPaneData {
	url: string;
	/** Runs in the in-memory incognito session and keeps no history. */
	incognito?: boolean;
	pageTitle?: string;
	faviconUrl?: string | null;
}

export interface DevtoolsPaneData {
	targetPaneId: string;
	targetTitle: string;
}

export type DiffFocusSide = "deletions" | "additions";

/** Narrows the pane to the files one chat turn changed. */
export interface DiffPaneFilter {
	/** Repo-relative paths; every other file is hidden. Absent, every file in `range` shows. */
	paths?: string[];
	/** Commits to diff instead of the workspace's scope. */
	range?: { fromHash: string; toHash: string };
}

export interface DiffPaneData {
	path: string;
	changeKey?: string;
	collapsedFiles: string[];
	/** Line to scroll to within `path`. `focusTick` bumps on each navigation
	 *  request so it can take precedence over an older cached scroll state. */
	focusLine?: number;
	focusSide?: DiffFocusSide;
	focusTick?: number;
	filter?: DiffPaneFilter;
}

export interface CommentPaneData {
	commentId: string;
	authorLogin: string;
	avatarUrl?: string;
	body: string;
	url?: string;
	path?: string;
	line?: number;
}

export interface PullRequestPaneData {
	repoFullName: string;
	number: number;
}

export interface PagePaneData {
	slug: string;
	pageId?: string;
	title?: string;
}

export interface EarlierChat {
	sessionId: string;
	/** The provider it ran on, such as "Claude". */
	label: string;
}

/** A chat's move to another provider or login, shown as a notice above it. */
export interface ChatMove {
	to: string;
	from: string;
	reason?: "usage_limit";
	/** When it moved; absent on moves saved before notices had times. */
	at?: number;
}

export interface ChatPaneData {
	terminalId: string;
	draftId?: string;
	sessionId: string | null;
	agent?: {
		id: string;
		sessionId?: string;
		/** The agent config chosen for the chat, such as 9Router: its address and token. */
		configId?: string;
	};
	pendingPrompt?: string;
	pendingAttachments?: Array<{
		attachmentId: string;
		name: string;
		mimeType: string;
	}>;
	queuedPrompts?: UserContent[][];
	launchPrompt?: string;
	/** The selected provider-list entry, independent of model changes. */
	providerEntryKey?: string;
	chatModelId?: string;
	chatEffortId?: string;
	chatModeId?: string;
	chatTitle?: string;
	/** Chats this pane ran before switching provider, oldest first; shown read-only above. */
	earlierChats?: EarlierChat[];
	/** The chat's last move, as older builds saved it; read as the only move when `moves` is absent. */
	lastMove?: ChatMove;
	/** The chat's moves, oldest first, the newest 20 kept. */
	moves?: ChatMove[];
	/** The agent (Settings › Agents) this chat was opened for; its settings open beside the chat. */
	agentProfileId?: string;
	/** A Organon agent's session: the pane reads it from the agent session store, not the host. */
	agentSession?: { id: string; agentName: string };
}

export interface FilesPaneData {
	kind: "files";
}

export interface ChangesListPaneData {
	kind: "changes-list";
}

export interface ReviewPaneData {
	kind: "review";
}

export interface PagesListPaneData {
	kind: "pages-list";
	page?: PagePaneData;
}

export const NEW_TAB_PANE_KIND = "new-tab";

export interface NewTabPaneData {
	kind: typeof NEW_TAB_PANE_KIND;
}

/**
 * Pointer to one subagent's transcript. The transcript itself is fetched
 * from the host on every read; only this pointer is persisted.
 */
export const SUBAGENT_PANE_KIND = "subagent";

export interface SubagentPaneData {
	terminalId: string;
	subagentId: string;
	agentId: AgentIdentityId;
	agentType?: string;
}

export type WorkspaceSearchKey =
	| "sessionId"
	| "terminalId"
	| "focusRequestId"
	| "subagentTerminalId"
	| "subagentId"
	| "subagentAgentId"
	| "subagentType"
	| "openUrl"
	| "openUrlTarget"
	| "openUrlRequestId";

/**
 * Drops the search params a deep link arrived with, once the hook that owns
 * them has acted. Router history is persisted with its search params and
 * replayed at boot, so a link left in the URL fires again on every relaunch
 * and on every Back onto that entry.
 */
export type ConsumeSearch = (keys: WorkspaceSearchKey[]) => void;

export interface PaneTarget {
	store: StoreApi<WorkspaceStore<PaneViewerData>>;
	reveal: () => void;
}

export type PaneViewerData =
	| FilePaneData
	| TerminalPaneData
	| ChatPaneData
	| BrowserPaneData
	| DevtoolsPaneData
	| DiffPaneData
	| CommentPaneData
	| PullRequestPaneData
	| PagePaneData
	| FilesPaneData
	| ChangesListPaneData
	| ReviewPaneData
	| PagesListPaneData
	| NewTabPaneData
	| SubagentPaneData;
