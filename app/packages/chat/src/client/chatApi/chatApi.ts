import type { z } from "zod";
import type { SessionOutline, StoredItem } from "../../core";
import type {
	backgroundSubagentInputSchema,
	ChatMovedTo,
	Cursor,
	cancelTurnInputSchema,
	closeSessionInputSchema,
	createSessionInputSchema,
	DiscoverSessionsResult,
	DurableEnvelope,
	discoverSessionsInputSchema,
	forkSessionInputSchema,
	getItemBodiesInputSchema,
	getItemsInputSchema,
	getOutlineInputSchema,
	getSessionInputSchema,
	getTurnChangesInputSchema,
	listSessionsInputSchema,
	promptInputSchema,
	queuedPromptInputSchema,
	RESET_REASONS,
	respondToApprovalInputSchema,
	respondToUsageLimitInputSchema,
	resumeQueueInputSchema,
	rewindSessionInputSchema,
	SessionStatus,
	setConfigOptionInputSchema,
	setModeInputSchema,
	steerSubagentInputSchema,
	stopBackgroundTaskInputSchema,
	UserContent,
	undoTurnFilesInputSchema,
	updateQueuedPromptInputSchema,
} from "../../protocol";

export type ChatSession = {
	sessionId: string;
	scopeId: string;
	harness: string;
	harnessSessionId: string | null;
	/** The host agent config the chat launched with; its env picks the account. */
	agentConfigId: string | null;
	/** Older hosts and older journal readers omit the additive profile field. */
	agentProfileId?: string | null;
	epoch: string;
	status: SessionStatus;
	title: string | null;
	queuedCount: number;
	updatedAt: number;
	closedAt: number | null;
	closedByUser: boolean;
};

export type CreateSessionResult = {
	sessionId: string;
	epoch: string;
};

export type GetSessionResult = {
	session: ChatSession | null;
	cursor: Cursor | null;
	/**
	 * Whether a harness process is still behind this session. The stored row
	 * outlives the process — after a host restart it still reads "idle" — so a
	 * caller that wants to prompt has to ask this, not the status.
	 */
	live: boolean;
	/** For a dead session, why it died, when the journal says. */
	lastError?: string;
	/** Set by the Rust host for a chat it moved to another provider. */
	movedTo?: ChatMovedTo;
};

export type ChatSessionListEntry = ChatSession & {
	live: boolean;
	terminalId: string | null;
};

export type PromptResult = {
	itemId: string;
	queued: boolean;
};

export type QueueState = {
	paused: boolean;
	prompts: {
		itemId: string;
		clientId?: string;
		content: UserContent[];
		/** `content` plus the hidden parts it leaves out. */
		fullContent: UserContent[];
		queuedAtMs: number;
	}[];
};

export type GetQueueResult = QueueState & { live: boolean };

export type ChatResetReason = (typeof RESET_REASONS)[number];

export type PageResult =
	| { ok: true; envelopes: DurableEnvelope[]; nextBefore: Cursor | null }
	| { ok: false; reset: ChatResetReason };

export type OutlineResult =
	| { ok: true; outline: SessionOutline }
	| { ok: false; reset: ChatResetReason };

export type ItemBodiesResult =
	| { ok: true; items: StoredItem[] }
	| { ok: false; reset: ChatResetReason };

export type TurnChangedFile = {
	/** Relative to the repository root. */
	path: string;
	status: "added" | "modified" | "deleted";
	/** Null for a binary file. */
	additions: number | null;
	deletions: number | null;
};

export type TurnChanges = {
	/** The repository root the paths are relative to. */
	root: string;
	before: string;
	after: string;
	files: TurnChangedFile[];
	/** Another chat in the same worktree ran a turn at the same time. */
	shared: boolean;
	/** `after` is a snapshot of a turn still running. */
	live: boolean;
	/** Its file changes were undone. */
	undone: boolean;
	/** Files that Undo left alone, because they had changed again since. */
	undoSkipped?: string[];
	/** Files whose turn result HEAD now holds, with nothing left to commit. */
	committed: string[];
};

export type TurnUndoResult =
	| {
			status: "undone";
			restored: string[];
			/** Changed again since the turn, by anyone, so left as they are. */
			skipped: string[];
	  }
	| {
			status: "refused";
			reason: "busy" | "head-moved" | "missing" | "shared" | "unsupported";
	  };

type Call<Schema extends z.ZodType, Output> = {
	input: z.input<Schema>;
	output: Output;
};

type WorkspaceCall<Schema extends z.ZodType, Output> = {
	input: z.input<Schema> & { workspaceId: string };
	output: Output;
};

/** The calls that change a chat, served by a host at `/chat-v3/trpc`. */
export type ChatMutations = {
	createSession: Call<typeof createSessionInputSchema, CreateSessionResult>;
	prompt: Call<typeof promptInputSchema, PromptResult>;
	removeQueuedPrompt: Call<typeof queuedPromptInputSchema, void>;
	steerQueuedPrompt: Call<typeof queuedPromptInputSchema, void>;
	updateQueuedPrompt: Call<typeof updateQueuedPromptInputSchema, void>;
	resumeQueue: Call<typeof resumeQueueInputSchema, void>;
	respondToUsageLimit: Call<typeof respondToUsageLimitInputSchema, void>;
	cancelTurn: Call<typeof cancelTurnInputSchema, void>;
	stopBackgroundTask: Call<typeof stopBackgroundTaskInputSchema, boolean>;
	steerSubagent: Call<
		typeof steerSubagentInputSchema,
		{ result: "steered" | "finished" }
	>;
	backgroundSubagent: Call<
		typeof backgroundSubagentInputSchema,
		{ result: "moved" | "refused" }
	>;
	respondToApproval: Call<typeof respondToApprovalInputSchema, void>;
	setMode: Call<typeof setModeInputSchema, void>;
	setConfigOption: Call<typeof setConfigOptionInputSchema, void>;
	closeSession: Call<typeof closeSessionInputSchema, void>;
	forkSession: WorkspaceCall<
		typeof forkSessionInputSchema,
		CreateSessionResult | null
	>;
	rewindSession: WorkspaceCall<
		typeof rewindSessionInputSchema,
		CreateSessionResult
	>;
	undoTurnFiles: WorkspaceCall<typeof undoTurnFilesInputSchema, TurnUndoResult>;
};

/** The calls that only read, served by a host at `/chat-v3/trpc`. */
export type ChatQueries = {
	getSession: Call<typeof getSessionInputSchema, GetSessionResult>;
	getQueue: Call<typeof getSessionInputSchema, GetQueueResult>;
	listSessions: Call<typeof listSessionsInputSchema, ChatSessionListEntry[]>;
	discoverSessions: Call<
		typeof discoverSessionsInputSchema,
		DiscoverSessionsResult
	>;
	getItems: Call<typeof getItemsInputSchema, PageResult>;
	getOutline: Call<typeof getOutlineInputSchema, OutlineResult>;
	getItemBodies: Call<typeof getItemBodiesInputSchema, ItemBodiesResult>;
	getTurnChanges: WorkspaceCall<
		typeof getTurnChangesInputSchema,
		TurnChanges | null
	>;
};

type ChatApi = ChatMutations & ChatQueries;

/** The chat API of one host, as a client calls it. */
export type ChatTransport = {
	[Procedure in keyof ChatApi]: (
		input: ChatApi[Procedure]["input"],
	) => Promise<ChatApi[Procedure]["output"]>;
};
