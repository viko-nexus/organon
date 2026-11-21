/** Turns a failed mail sign-in into words, keeping the server's own reason. */
export function mailFailureText(
	failure: { kind: "auth" | "connect" | "missing"; message: string },
	labels: { refused: string; unreachable: string },
): string {
	if (failure.kind === "auth") return `${labels.refused}\n${failure.message}`;
	if (failure.kind === "connect")
		return `${labels.unreachable}\n${failure.message}`;
	return failure.message;
}
