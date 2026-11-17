export function agentSessionId(): string | undefined {
	return process.env.ORGANON_PANE_ID || process.env.ORGANON_TERMINAL_ID;
}
