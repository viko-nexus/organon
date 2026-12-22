import type { FrontDoorConfig } from "../chat-v3";
import type { ServerMessage } from "./types.ts";

const POST_LIMIT_MS = 5_000;
/** Well under the Rust queue's 4096, so one batch cannot make every client lag. */
const MAX_BATCH = 256;

/**
 * Hands the event bus's broadcasts to the Rust host's `/events` queue
 * (phase 13, 6-4e-5a, `ORGANON_NEXT_EVENTS=1`). Events go in batches, in the
 * order they were broadcast, one request at a time; a batch that fails twice
 * is logged and dropped, as a dead socket's events are.
 */
export function createRustEvents(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): (message: ServerMessage) => void {
	const queue: ServerMessage[] = [];
	let sending = false;
	const post = async (events: ServerMessage[]) => {
		const response = await fetchImpl(`${endpoint}/next/events`, {
			method: "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			body: JSON.stringify({ events }),
			signal: AbortSignal.timeout(POST_LIMIT_MS),
		});
		if (!response.ok) {
			throw new Error(`The Rust host answered ${response.status} to events`);
		}
	};
	const drain = async () => {
		sending = true;
		while (queue.length > 0) {
			const events = queue.splice(0, MAX_BATCH);
			try {
				await post(events).catch(() => post(events));
			} catch (error) {
				console.error("[event-bus] Rust host dropped events", {
					count: events.length,
					error,
				});
			}
		}
		sending = false;
	};
	return (message) => {
		queue.push(message);
		if (!sending) void drain();
	};
}
