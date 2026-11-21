/** The kind main attached to a mail error: "auth", "connect" or "missing". */
export function mailErrorKind(error: unknown): string | null {
	const kind = (error as { data?: { cause?: { kind?: unknown } } } | null)?.data
		?.cause?.kind;
	return typeof kind === "string" ? kind : null;
}
