import {
	type AgentLaunchConfig,
	findLinkedAgent,
} from "renderer/lib/agent-launch-command";

export function shortcutPresets<T extends { agentId?: string }>(
	presets: readonly T[],
	agents: readonly AgentLaunchConfig[] | undefined,
): T[] {
	return presets.filter((preset) => !findLinkedAgent(agents, preset.agentId));
}
