/** Rust-issued IDs retain their owner after restart or disabling the front door. */
export function isRustSession(sessionId: string): boolean {
	return /^rust:[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(sessionId);
}

export function assertNodeSession(sessionId: string): void {
	if (isRustSession(sessionId)) {
		throw new Error(
			`Chat ${sessionId} is owned by the Rust host. Restart Organon to open it.`,
		);
	}
}

/** The first Rust-owned ID in any field named `…sessionId`, at any depth. */
function rustSessionIn(value: unknown, depth = 0): string | null {
	if (depth > 8 || typeof value !== "object" || value === null) return null;
	for (const [key, field] of Object.entries(value)) {
		if (
			/sessionid$/i.test(key) &&
			typeof field === "string" &&
			isRustSession(field)
		)
			return field;
		const nested = rustSessionIn(field, depth + 1);
		if (nested) return nested;
	}
	return null;
}

/**
 * Commands that change a chat fail for a Rust-owned one before they run, so no caller (the
 * relay tunnel, the CLI, in-process jobs) can start or touch an agent for it in Node.
 * Commands typed to return a Promise reject; the others throw.
 */
export function refuseRustSessions<T extends object>(
	commands: T,
	kinds: { reads: ReadonlySet<keyof T>; promises: ReadonlySet<keyof T> },
): T {
	const guarded = { ...commands };
	for (const name of Object.keys(commands) as Array<keyof T>) {
		const command = commands[name];
		if (typeof command !== "function" || kinds.reads.has(name)) continue;
		guarded[name] = ((input: unknown, ...rest: unknown[]) => {
			const owned = rustSessionIn(input);
			if (owned) {
				if (!kinds.promises.has(name)) assertNodeSession(owned);
				return Promise.resolve().then(() => assertNodeSession(owned));
			}
			return command.call(commands, input, ...rest);
		}) as T[keyof T];
	}
	return guarded;
}
