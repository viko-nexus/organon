/** One shell word: single quotes, with each `'` closed, escaped and reopened. */
function shellQuote(text: string): string {
	return `'${text.replace(/'/g, "'\\''")}'`;
}

/**
 * Claude Code, started on a prompt, in a server's chat panel. The prompt is
 * one line so a shell that reads it as typed input runs it once.
 */
export function serverChatCommand(prompt: string): string {
	return `claude ${shellQuote(prompt.replace(/\s*\n\s*/g, " "))}`;
}
