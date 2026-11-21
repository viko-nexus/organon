/**
 * The official install command of each agent CLI Organon chats with, keyed by
 * binary. One list for the chat catalogue (its upgrade hint) and the terminal
 * wrappers (their "not found" message).
 */
export const AGENT_CLI_INSTALL_COMMANDS: Readonly<Record<string, string>> =
	Object.freeze({
		claude: "npm i -g @anthropic-ai/claude-code@latest",
		codex: "npm i -g @openai/codex@latest",
		gemini: "npm i -g @google/gemini-cli@latest",
		opencode: "npm i -g opencode-ai@latest",
	});

export function agentCliInstallCommand(binary: string): string | null {
	return Object.hasOwn(AGENT_CLI_INSTALL_COMMANDS, binary)
		? (AGENT_CLI_INSTALL_COMMANDS[binary] ?? null)
		: null;
}
