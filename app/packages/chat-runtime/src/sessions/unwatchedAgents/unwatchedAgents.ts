/**
 * An open chat keeps its agent running (the ACP adapter plus the agent's own
 * process, a few hundred MB together) until the chat is closed. An agent that
 * is resting and that no chat pane is showing is stopped after a while; the
 * chat is not closed, and its pane starts the agent again, resuming the same
 * agent session, the next time it is shown.
 */
export const UNWATCHED_AGENT_STOP_MS = 10 * 60_000;

export interface AgentView {
	sessionId: string;
	status: string;
	/** A turn, prompt, steer or start is in progress. */
	busy: boolean;
	queuedCount: number;
	backgroundTasks: number;
}

/** Only an agent waiting for the next prompt, with nothing left to do. */
function resting(agent: AgentView): boolean {
	return (
		agent.status === "idle" &&
		!agent.busy &&
		agent.queuedCount === 0 &&
		agent.backgroundTasks === 0
	);
}

export function createUnwatchedAgentReaper(deps: {
	agents: () => Iterable<AgentView>;
	/** How many chat panes are showing the session now. */
	watchers: (sessionId: string) => number;
	stop: (sessionId: string) => Promise<void>;
	now?: () => number;
	stopAfterMs?: number;
}) {
	const now = deps.now ?? Date.now;
	const stopAfterMs = deps.stopAfterMs ?? UNWATCHED_AGENT_STOP_MS;
	const unwatchedSince = new Map<string, number>();

	return {
		/** Stops the agents that have rested unwatched long enough. */
		async sweep(): Promise<string[]> {
			const at = now();
			const present = new Set<string>();
			const due: string[] = [];
			for (const agent of deps.agents()) {
				present.add(agent.sessionId);
				if (!resting(agent) || deps.watchers(agent.sessionId) > 0) {
					unwatchedSince.delete(agent.sessionId);
					continue;
				}
				const since = unwatchedSince.get(agent.sessionId) ?? at;
				unwatchedSince.set(agent.sessionId, since);
				if (at - since >= stopAfterMs) due.push(agent.sessionId);
			}
			for (const sessionId of unwatchedSince.keys()) {
				if (!present.has(sessionId)) unwatchedSince.delete(sessionId);
			}
			const stopped: string[] = [];
			for (const sessionId of due) {
				unwatchedSince.delete(sessionId);
				try {
					await deps.stop(sessionId);
					stopped.push(sessionId);
				} catch (error) {
					console.warn(
						`[chat-runtime] could not stop the unwatched agent of ${sessionId}`,
						error,
					);
				}
			}
			return stopped;
		},
	};
}
