const USER_MESSAGE_MAX = 1_500;
const AGENT_MESSAGE_MAX = 3_000;
const SUGGESTION_MAX = 160;

/**
 * The prompt that asks a small model for the user's likely next message in a
 * chat, from the last exchange only.
 */
export function buildSuggestionPrompt({
	userMessage,
	agentMessage,
}: {
	userMessage: string;
	agentMessage: string;
}): string {
	return [
		"You suggest the next message a user will type in a chat with a coding agent.",
		"Read the last exchange below. Reply with ONE short message (at most 12 words) the user would most likely send next, written in the same language and tone the user writes in.",
		"Reply with the message only: no quotes, no label, no explanation. If no useful next message is clear, reply with NONE.",
		"",
		`<user>\n${userMessage.slice(0, USER_MESSAGE_MAX)}\n</user>`,
		// The end of a reply is where an agent asks what to do next.
		`<agent>\n${agentMessage.slice(-AGENT_MESSAGE_MAX)}\n</agent>`,
	].join("\n");
}

/**
 * Flags that take a CLI's tools away, or make them read-only, for a
 * suggestion run, checked against each CLI's --help on 2026-11-26. Null for
 * a preset with no known such flag: it gets no suggestion.
 */
export function suggestionSafeArgs(presetId: string): string[] | null {
	switch (presetId) {
		case "claude":
			// `--tools ""` turns off every built-in tool; MCP is already off.
			return ["--tools", ""];
		case "codex":
			return ["--sandbox", "read-only"];
		case "gemini":
			return ["--approval-mode", "plan"];
		case "agy":
			return ["--mode", "plan"];
		// Their headless commands are read-only already.
		case "opencode":
		case "pi":
		case "mastracode":
			return [];
		default:
			return null;
	}
}

/**
 * The suggestion in a model's answer, or null when it gave none. The last
 * line is the answer: a CLI can print a banner or a loading line first.
 */
export function parseSuggestion(output: string): string | null {
	const line = output
		.split(/\r?\n/)
		.map((part) => part.trim())
		.filter((part) => part !== "")
		.at(-1);
	if (!line) return null;
	const text = line
		.replace(/^(suggestion|saran|next message)\s*:\s*/i, "")
		.replace(/^["'`“”‘’]+|["'`“”‘’]+$/g, "")
		.trim();
	if (!text || /^none\.?$/i.test(text) || text.length > SUGGESTION_MAX) {
		return null;
	}
	return text;
}
