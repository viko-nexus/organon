/**
 * Organon keeps error reports on this machine: each one is a log line in the
 * host-service output, and nothing is sent anywhere.
 */
export function reportAttachmentResolveFailure(error: unknown): void {
	console.error("[host-service] attachment resolve failed:", error);
}

export function reportUsageWorkerCrash(error: unknown): void {
	console.error("[host-service] usage worker crashed:", error);
}

export async function captureFatalStartupError(error: unknown): Promise<void> {
	console.error("[host-service] fatal startup error:", error);
}

export function reportTunnelRescue(
	reason: string,
	detail: Record<string, string | number>,
): void {
	console.warn(`[host-service] tunnel rescue: ${reason}`, detail);
}
