import type { FrontDoorConfig } from "../chat-agents";
import type { ServerMessage } from "./types.ts";

const POST_LIMIT_MS = 5_000;
/** Well under the Rust queue's 4096, so one batch cannot make every client lag. */
const MAX_BATCH = 256;
/** Under the Rust route's 8 MiB body limit; one larger event is sent alone. */
const MAX_BATCH_BYTES = 1 << 20;

/**
 * Hands the event bus's broadcasts to the Rust host's `/events` queue
 * (phase 13, 6-4e-5a, `ORGANON_NEXT_EVENTS=1`). Events go in batches, in the
 * order they were broadcast, one request at a time; a batch that fails twice
 * is logged and dropped, as a dead socket's events are. Each batch carries
 * this process's `epoch` and a rising `seq`, so the Rust host sends a retried
 * batch only once.
 */
export function createRustEvents(
	{ endpoint, secret }: FrontDoorConfig,
	fetchImpl: typeof fetch = fetch,
): (message: ServerMessage) => void {
	const epoch = crypto.randomUUID();
	let seq = 0;
	const queue: string[] = [];
	let sending = false;
	const post = async (body: string) => {
		const response = await fetchImpl(`${endpoint}/next/events`, {
			method: "POST",
			headers: {
				authorization: `Bearer ${secret}`,
				"content-type": "application/json",
			},
			body,
			signal: AbortSignal.timeout(POST_LIMIT_MS),
		});
		if (!response.ok) {
			throw new Error(`The Rust host answered ${response.status} to events`);
		}
	};
	const nextBatch = (): string[] => {
		const batch: string[] = [];
		let bytes = 0;
		while (queue.length > 0 && batch.length < MAX_BATCH) {
			const size = Buffer.byteLength(queue[0] ?? "");
			if (batch.length > 0 && bytes + size > MAX_BATCH_BYTES) break;
			bytes += size;
			batch.push(queue.shift() ?? "");
		}
		return batch;
	};
	const drain = async () => {
		sending = true;
		while (queue.length > 0) {
			const events = nextBatch();
			seq += 1;
			const body = `{"epoch":${JSON.stringify(epoch)},"seq":${seq},"events":[${events.join(",")}]}`;
			try {
				await post(body).catch(() => post(body));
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
		queue.push(JSON.stringify(message));
		if (!sending) void drain();
	};
}
