import type {
	ChatSession,
	ChatTransport,
	PageResult,
	PromptResult,
	QueueState,
} from "../../client/chatApi";
import { emptySnapshot, outlineSnapshot, reduceMany } from "../../core";
import type { Cursor } from "../../protocol/cursor";
import type {
	Delta,
	DeltaChannel,
	DurableEnvelope,
	DurableEvent,
	Envelope,
	SessionState,
	Turn,
} from "../../protocol/envelope";
import { isDeltaEnvelope, isDurableEnvelope } from "../../protocol/envelope";
import type { Item, UserContent } from "../../protocol/items";

export type FakeChatEvent =
	| { kind: "turn"; turn: Turn }
	| { kind: "item"; item: Item; turnId: string }
	| { kind: "session"; session: Partial<SessionState> }
	| { kind: "delta"; delta: Delta };

/** What the agent of every chat on this host does: `start` once, then one turn per prompt. */
export type FakeChatScript = {
	start?: FakeChatEvent[];
	turns: FakeChatEvent[][];
	steerableSubagents?: string[];
	backgroundableSubagents?: string[];
};

export type FakeStreamOptions = {
	since?: Cursor;
	deltas: readonly DeltaChannel[];
	nestedSubagents?: boolean;
};

export type FakeChatHost = {
	transport: ChatTransport;
	/** The session stream, as a host serves it at `/sessions/:id/stream`. */
	subscribe(
		sessionId: string,
		options: FakeStreamOptions,
		send: (envelope: Envelope) => void,
	): () => void;
	/** Sends a frame to the session's open streams; a durable one is journaled first. */
	publish(envelope: Envelope): void;
	journal(sessionId: string): DurableEnvelope[];
	status(sessionId: string): SessionState["status"] | undefined;
	live(sessionId: string): boolean;
	/** Every session created, in order; each started its own agent. */
	sessionIds(): string[];
};

type Subscriber = {
	send(envelope: Envelope): void;
	deltas: ReadonlySet<DeltaChannel>;
	nested: boolean;
};

type FakeSession = {
	row: ChatSession;
	state: SessionState;
	journal: DurableEnvelope[];
	subscribers: Set<Subscriber>;
	live: boolean;
	turnsRun: number;
	queue: QueueState["prompts"];
	prompts: Map<string, PromptResult>;
};

const nextTick = () => new Promise((resolve) => setTimeout(resolve, 0));

// shortcut: any item with a parent is a subagent's; the real hosts walk the tree of subagent tool calls.
function isSubagentItem(item: Item): boolean {
	return item.kind !== "approval_request" && item.parentItemId !== undefined;
}

function hiddenFromFlatView(envelope: Envelope): boolean {
	return (
		isDurableEnvelope(envelope) &&
		envelope.event.type === "item" &&
		isSubagentItem(envelope.event.item)
	);
}

function flat<Entry extends { item: Item }>(
	nested: boolean | undefined,
	entries: Entry[],
): Entry[] {
	return nested
		? entries
		: entries.filter((entry) => !isSubagentItem(entry.item));
}

function visible(content: UserContent[]): UserContent[] {
	return content.filter((part) => !(part.type === "text" && part.hidden));
}

/** A chat host that serves the chat API from memory, with a scripted agent behind each chat. */
export function createFakeChatHost(script: FakeChatScript): FakeChatHost {
	const sessions = new Map<string, FakeSession>();

	const sessionOf = (sessionId: string): FakeSession => {
		const session = sessions.get(sessionId);
		if (!session) throw new Error(`chat session ${sessionId} not found`);
		return session;
	};

	const lastSeq = (session: FakeSession) =>
		session.journal.at(-1)?.cursor.seq ?? 0;

	const deliver = (session: FakeSession, envelope: Envelope) => {
		for (const subscriber of [...session.subscribers]) {
			if (isDeltaEnvelope(envelope)) {
				if (!subscriber.deltas.has(envelope.delta.type)) continue;
			} else if (!subscriber.nested && hiddenFromFlatView(envelope)) continue;
			subscriber.send(envelope);
		}
	};

	const publish = (envelope: Envelope) => {
		const session = sessionOf(envelope.sessionId);
		if (isDurableEnvelope(envelope)) session.journal.push(envelope);
		deliver(session, envelope);
	};

	const append = (session: FakeSession, event: DurableEvent) => {
		if (event.type === "session") session.state = event.session;
		session.row.status = session.state.status;
		session.row.updatedAt = Date.now();
		publish({
			v: 1,
			sessionId: session.row.sessionId,
			cursor: { epoch: session.row.epoch, seq: lastSeq(session) + 1 },
			ts: Date.now(),
			event,
		});
	};

	const play = (session: FakeSession, event: FakeChatEvent) => {
		switch (event.kind) {
			case "turn":
				return append(session, { type: "turn", turn: event.turn });
			case "item":
				return append(session, {
					type: "item",
					item: event.item,
					turnId: event.turnId,
				});
			case "session":
				return append(session, {
					type: "session",
					session: { ...session.state, ...event.session },
				});
			case "delta":
				return publish({
					v: 1,
					sessionId: session.row.sessionId,
					ts: Date.now(),
					delta: event.delta,
				});
		}
	};

	const runTurn = async (session: FakeSession, userMessage: Item) => {
		const events = script.turns[session.turnsRun++] ?? [];
		const turnId =
			events.find((event) => event.kind === "turn")?.turn.id ??
			`turn-${session.turnsRun}`;
		play(session, { kind: "session", session: { status: "running" } });
		let sent = false;
		for (const event of events) {
			await nextTick();
			if (!session.live) return;
			play(session, event);
			if (!sent && event.kind === "turn") {
				play(session, { kind: "item", item: userMessage, turnId });
				sent = true;
			}
		}
		if (!sent) play(session, { kind: "item", item: userMessage, turnId });
	};

	const replay = (session: FakeSession, since: Cursor | undefined) => {
		if (!since) return { ok: true as const, envelopes: session.journal };
		if (since.epoch !== session.row.epoch) {
			return { ok: false as const, reset: "epoch_changed" };
		}
		if (since.seq > lastSeq(session)) {
			return { ok: false as const, reset: "invalid_cursor" };
		}
		return {
			ok: true as const,
			envelopes: session.journal.filter(
				(envelope) => envelope.cursor.seq > since.seq,
			),
		};
	};

	const snapshotOf = (session: FakeSession) =>
		reduceMany(emptySnapshot(), session.journal);

	const unserved = (name: string) => () =>
		Promise.reject(new Error(`the fake chat host does not serve ${name}`));

	const transport: ChatTransport = {
		async createSession(input) {
			const sessionId = crypto.randomUUID();
			const now = Date.now();
			const session: FakeSession = {
				row: {
					sessionId,
					scopeId: input.workspaceId,
					harness: input.harness,
					harnessSessionId: null,
					agentConfigId: input.agentConfigId ?? null,
					epoch: crypto.randomUUID(),
					status: "idle",
					title: null,
					queuedCount: 0,
					updatedAt: now,
					closedAt: null,
					closedByUser: false,
				},
				state: { status: "idle", harness: input.harness },
				journal: [],
				subscribers: new Set(),
				live: true,
				turnsRun: 0,
				queue: [],
				prompts: new Map(),
			};
			sessions.set(sessionId, session);
			for (const event of script.start ?? []) play(session, event);
			return { sessionId, epoch: session.row.epoch };
		},

		async prompt(input) {
			const session = sessionOf(input.sessionId);
			const known = session.prompts.get(input.commandId);
			if (known) return known;
			const itemId = crypto.randomUUID();
			const { state } = session;
			const queued =
				state.status !== "idle" ||
				state.usageLimit !== undefined ||
				state.queuePaused === true;
			const result = { itemId, queued };
			session.prompts.set(input.commandId, result);
			if (queued) {
				session.queue.push({
					itemId,
					clientId: input.clientId,
					content: visible(input.content),
					fullContent: input.content,
					queuedAtMs: Date.now(),
				});
				session.row.queuedCount = session.queue.length;
				return result;
			}
			void runTurn(session, {
				id: itemId,
				kind: "user_message",
				startedAtMs: Date.now(),
				clientId: input.clientId,
				content: visible(input.content),
			});
			return result;
		},

		async getSession({ sessionId }) {
			const session = sessions.get(sessionId);
			if (!session) return { session: null, cursor: null, live: false };
			return {
				session: { ...session.row },
				cursor: { epoch: session.row.epoch, seq: lastSeq(session) },
				live: session.live,
			};
		},

		async getQueue({ sessionId }) {
			const session = sessions.get(sessionId);
			if (!session?.live) return { live: false, paused: false, prompts: [] };
			return {
				live: true,
				paused: session.state.usageLimit !== undefined,
				prompts: [...session.queue],
			};
		},

		async getItems(input): Promise<PageResult> {
			const session = sessions.get(input.sessionId);
			if (!session) return { ok: false, reset: "session_not_found" };
			const { before } = input;
			if (before && before.epoch !== session.row.epoch) {
				return { ok: false, reset: "epoch_changed" };
			}
			const limit = input.limit ?? 200;
			const older = before
				? session.journal.filter((envelope) => envelope.cursor.seq < before.seq)
				: session.journal;
			const page = older.slice(-limit);
			const oldest = page[0];
			return {
				ok: true,
				envelopes: input.nestedSubagents
					? page
					: page.filter((envelope) => !hiddenFromFlatView(envelope)),
				nextBefore:
					older.length > limit && oldest
						? { epoch: session.row.epoch, seq: oldest.cursor.seq }
						: null,
			};
		},

		async getOutline({ sessionId, nestedSubagents }) {
			const session = sessions.get(sessionId);
			if (!session) return { ok: false, reset: "session_not_found" };
			const outline = outlineSnapshot(snapshotOf(session));
			return {
				ok: true,
				outline: {
					...outline,
					items: flat(nestedSubagents, outline.items),
				},
			};
		},

		async getItemBodies({ sessionId, itemIds, nestedSubagents }) {
			const session = sessions.get(sessionId);
			if (!session) return { ok: false, reset: "session_not_found" };
			const { items } = snapshotOf(session);
			const found = itemIds.flatMap((id) => {
				const stored = items.get(id);
				return stored ? [stored] : [];
			});
			return {
				ok: true,
				items: flat(nestedSubagents, found),
			};
		},

		async steerSubagent({ taskId }) {
			return {
				result: script.steerableSubagents?.includes(taskId)
					? "steered"
					: "finished",
			};
		},

		async backgroundSubagent({ taskId }) {
			return {
				result: script.backgroundableSubagents?.includes(taskId)
					? "moved"
					: "refused",
			};
		},

		async respondToUsageLimit() {},

		async closeSession({ sessionId }) {
			const session = sessions.get(sessionId);
			if (!session) return;
			session.live = false;
			session.row.closedAt = Date.now();
		},

		async listSessions() {
			return [...sessions.values()].map((session) => ({
				...session.row,
				live: session.live,
				terminalId: null,
			}));
		},

		removeQueuedPrompt: unserved("removeQueuedPrompt"),
		steerQueuedPrompt: unserved("steerQueuedPrompt"),
		updateQueuedPrompt: unserved("updateQueuedPrompt"),
		resumeQueue: unserved("resumeQueue"),
		cancelTurn: unserved("cancelTurn"),
		stopBackgroundTask: unserved("stopBackgroundTask"),
		respondToApproval: unserved("respondToApproval"),
		setMode: unserved("setMode"),
		setConfigOption: unserved("setConfigOption"),
		forkSession: unserved("forkSession"),
		rewindSession: unserved("rewindSession"),
		undoTurnFiles: unserved("undoTurnFiles"),
		discoverSessions: unserved("discoverSessions"),
		getTurnChanges: unserved("getTurnChanges"),
	};

	return {
		transport,
		publish,

		subscribe(sessionId, options, send) {
			const session = sessions.get(sessionId);
			if (!session) {
				send({
					v: 1,
					sessionId,
					ts: Date.now(),
					reset: { reason: "session_not_found" },
				});
				return () => {};
			}
			const subscriber: Subscriber = {
				send,
				deltas: new Set(options.deltas),
				nested: options.nestedSubagents === true,
			};
			const replayed = replay(session, options.since);
			if (replayed.ok) {
				for (const envelope of replayed.envelopes) {
					if (subscriber.nested || !hiddenFromFlatView(envelope))
						send(envelope);
				}
			} else {
				send({
					v: 1,
					sessionId,
					ts: Date.now(),
					reset: { reason: replayed.reset },
				});
			}
			session.subscribers.add(subscriber);
			return () => session.subscribers.delete(subscriber);
		},

		journal: (sessionId) => [...(sessions.get(sessionId)?.journal ?? [])],
		status: (sessionId) => sessions.get(sessionId)?.state.status,
		live: (sessionId) => sessions.get(sessionId)?.live === true,
		sessionIds: () => [...sessions.keys()],
	};
}
