/** What the types-only terminal and daemon modules do if called: host-service no longer runs. */
export function notServed(): never {
	throw new Error(
		"host-service no longer runs; the Rust host serves terminals and the pty daemon",
	);
}
