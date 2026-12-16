import type { ChatCheckpoints } from "./checkpoints";
import type { ChatCommands } from "./commands";
import { CommandDedupe, createCommands } from "./commands";
import type { ChatDb, OpenChatDb } from "./db";
import { createChatDb } from "./db";
import type { ChatJournalOptions } from "./journal";
import { ChatJournal } from "./journal";
import { ChatSessionStore } from "./projection";
import { type PurgeInactiveOptions, purgeInactiveSessions } from "./retention";
import { SelectionMemory, type SelectionScope } from "./selections";
import type { HarnessRegistry, LiveSessionObserver } from "./sessions";
import { createUnwatchedAgentReaper, LiveSessionRegistry } from "./sessions";
import type { Schedule, Sink, SubscribeOptions, Subscription } from "./stream";
import { SubagentItems, SubscriptionHub } from "./stream";

export * from "./checkpoints";
export * from "./commands";
export * from "./db";
export * from "./harness";
export * from "./journal";
export { isRustSession } from "./ownership";
export * from "./projection";
export * from "./replay";
export * from "./retention";
export * from "./router";
export * from "./selections";
export * from "./sessions";
export * from "./stream";

export type ChatRuntimeOptions = {
	dataDir: string;
	migrationsFolder?: string;
	openDatabase?: OpenChatDb;
	harnesses?: HarnessRegistry;
	observer?: LiveSessionObserver;
	checkpoints?: ChatCheckpoints;
	schedule?: Schedule;
	bootstrapLimit?: number;
	dedupeCapacity?: number;
	onSessionChanged?: ChatJournalOptions["onSessionChanged"];
	onAppend?: ChatJournalOptions["onAppend"];
	usageLimitGraceMs?: number;
	/**
	 * Where a chat's picks are remembered. A config that sends the agent to
	 * another endpoint (9Router) offers other models, so the host gives it its
	 * own; the default is the harness.
	 */
	selectionScope?: SelectionScope;
};

export type ChatRuntime = {
	journal: ChatJournal;
	sessions: ChatSessionStore;
	db: ChatDb;
	live: LiveSessionRegistry;
	subscriptions: SubscriptionHub;
	commands: ChatCommands;
	subscribe(
		sessionId: string,
		options: SubscribeOptions,
		sink: Sink,
	): Subscription;
	/** Deletes chats with no activity since `before`; see `purgeInactiveSessions`. */
	purgeInactive(options: PurgeInactiveOptions): number;
	/**
	 * Stops the agents that rested with no chat pane showing them for a while;
	 * see `createUnwatchedAgentReaper`. Returns the chats whose agent stopped.
	 */
	stopUnwatchedAgents(): Promise<string[]>;
	dispose(): Promise<void>;
};

export function createChatRuntime(options: ChatRuntimeOptions): ChatRuntime {
	const db = (options.openDatabase ?? createChatDb)({
		dataDir: options.dataDir,
		migrationsFolder: options.migrationsFolder,
	});
	const journal = new ChatJournal(db, {
		onSessionChanged: options.onSessionChanged,
		onAppend: options.onAppend,
	});
	journal.settleAllStranded(Date.now());
	const sessions = new ChatSessionStore(db);
	const subagentItems = new SubagentItems(db);
	const subscriptions = new SubscriptionHub(db, {
		schedule: options.schedule,
		bootstrapLimit: options.bootstrapLimit,
		subagentItems,
	});
	const live = new LiveSessionRegistry({
		journal,
		publish: (envelope) => subscriptions.publish(envelope),
		harnesses: options.harnesses ?? new Map(),
		observer: options.observer,
		usageLimitGraceMs: options.usageLimitGraceMs,
		checkpoints: options.checkpoints,
	});
	const unwatchedAgents = createUnwatchedAgentReaper({
		agents: () =>
			live.list().map((session) => ({
				sessionId: session.sessionId,
				status: session.state.status,
				busy: session.busy,
				queuedCount: session.queuedCount,
				backgroundTasks: session.state.backgroundTasks?.length ?? 0,
			})),
		watchers: (sessionId) => subscriptions.subscriberCount(sessionId),
		// The chat stays open; only its agent stops. Announcing it lets a pane
		// that opens later see the chat is not live and start the agent again.
		stop: async (sessionId) => {
			await live.dispose(sessionId);
			journal.announce(sessionId);
		},
	});
	const commands = createCommands({
		journal,
		db,
		sessions,
		live,
		checkpoints: options.checkpoints,
		dedupe: new CommandDedupe(options.dedupeCapacity),
		subagentItems,
		selections: new SelectionMemory(db),
		selectionScope: options.selectionScope,
	});

	return {
		journal,
		sessions,
		db,
		live,
		subscriptions,
		commands,
		subscribe: (sessionId, subscribeOptions, sink) =>
			subscriptions.subscribe(sessionId, subscribeOptions, sink),
		purgeInactive: (purgeOptions) =>
			purgeInactiveSessions({ db, journal, live, subagentItems }, purgeOptions),
		stopUnwatchedAgents: () => unwatchedAgents.sweep(),
		dispose: async () => {
			try {
				await live.disposeAll();
			} finally {
				try {
					subscriptions.dispose();
				} finally {
					db.$client.close();
				}
			}
		},
	};
}
