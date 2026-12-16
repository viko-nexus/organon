import {
	type AgentLaunchConfig,
	findLinkedAgent,
} from "renderer/lib/agent-launch-command";

/**
 * A shortcut of a phase 4 role, whose row is gone (its agent took over): run as saved, it would
 * start the role without its rules.
 */
export function isRolePreset(
	preset: { agentId?: string; commands: readonly string[] },
	agents: readonly AgentLaunchConfig[] | undefined,
): boolean {
	return (
		preset.agentId !== undefined &&
		!findLinkedAgent(agents, preset.agentId) &&
		preset.commands.some((command) => / --agent[ =]/.test(command))
	);
}

export function shortcutPresets<T extends { agentId?: string }>(
	presets: readonly T[],
	agents: readonly AgentLaunchConfig[] | undefined,
): T[] {
	return presets.filter((preset) => !findLinkedAgent(agents, preset.agentId));
}
