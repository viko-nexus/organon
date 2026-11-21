/** What a failed reading means for the owner, from ssh's exit code and stderr. */
export type ServerStatus =
	| "ok"
	/** No key the server accepts; Organon never falls back to a password. */
	| "needs_key"
	/** The host key is not in known_hosts yet: open a terminal once to trust it. */
	| "host_key_unknown"
	/** The host key changed: possibly a rebuilt server, possibly an attack. */
	| "host_key_changed"
	| "unreachable"
	| "error";

export function classifySshFailure(
	exitCode: number | null,
	stderr: string,
): Exclude<ServerStatus, "ok"> {
	if (/REMOTE HOST IDENTIFICATION HAS CHANGED/i.test(stderr)) {
		return "host_key_changed";
	}
	if (/host key verification failed|no \S+ host key is known/i.test(stderr)) {
		return "host_key_unknown";
	}
	if (/permission denied/i.test(stderr)) return "needs_key";
	if (
		exitCode === 255 &&
		/could not resolve|timed out|connection refused|no route to host|network is unreachable|connection closed|connection reset/i.test(
			stderr,
		)
	) {
		return "unreachable";
	}
	return "error";
}
