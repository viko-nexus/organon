import { reportUsageWorkerCrash } from "../error-log.ts";
import { HostWorkerPool } from "./host-worker-pool.ts";

let pool: HostWorkerPool | null = null;

/**
 * A scan leaves its worker holding a few hundred MB of heap. The worker keeps
 * no cache between scans and only Usage pages ask for one, so it is let go a
 * minute after the last scan instead of keeping that memory for 30 minutes.
 */
export const USAGE_WORKER_IDLE_MS = 60_000;

/** Usage scans read many GB of agent logs. The cap bounds the worker's V8
 * heap (not off-heap buffers); with no main-thread fallback, a scan that
 * exhausts it fails its request, not the host. */
export function getUsageWorkerPool(): HostWorkerPool {
	pool ??= new HostWorkerPool({
		name: "usage-worker",
		concurrency: 1,
		idleTimeoutMs: USAGE_WORKER_IDLE_MS,
		resourceLimits: { maxOldGenerationSizeMb: 1536 },
		noInlineFallback: {
			pauseAfterCrashMs: 10 * 60 * 1000,
			onPause: reportUsageWorkerCrash,
		},
	});
	return pool;
}

export async function disposeUsageWorkerPool(): Promise<void> {
	const current = pool;
	pool = null;
	await current?.dispose();
}
