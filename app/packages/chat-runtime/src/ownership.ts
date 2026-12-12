/** Rust-issued IDs retain their owner after restart or disabling the front door. */
export function isRustSession(sessionId: string): boolean {
	return /^rust:[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(sessionId);
}

export function assertNodeSession(sessionId: string): void {
	if (isRustSession(sessionId)) {
		throw new Error(`Chat ${sessionId} is owned by the Rust host`);
	}
}
