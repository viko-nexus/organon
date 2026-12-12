import { hasShellSyntax } from "@organon/shared/agent-prompt-launch";
import { PROVIDER_KEY_ENV } from "@organon/shared/provider-key";
import { joinCommandArgsWithEnv, parseLaunchCommandString } from "./argv";

export interface AgentLaunchConfig {
	id?: string;
	presetId?: string;
	/** Set on a role, which shares its provider's preset id. */
	parentId?: string | null;
	command: string;
	args: string[];
	env?: Record<string, string>;
}

interface AgentCommandPatch {
	command: string;
	args: string[];
	env: Record<string, string>;
}

interface LinkedPresetLaunch {
	agentId?: string;
	commands: string[];
}

function areEnvMapsEqual(
	left: Record<string, string>,
	right: Record<string, string>,
): boolean {
	const leftEntries = Object.entries(left);
	const rightEntries = Object.entries(right);
	if (leftEntries.length !== rightEntries.length) return false;
	return leftEntries.every(([key, value]) => right[key] === value);
}

export function getAgentCommandText(agent: AgentLaunchConfig): string {
	if (agent.args.length === 0 && hasShellSyntax(agent.command)) {
		const envPrefix = joinCommandArgsWithEnv("", [], agent.env);
		return envPrefix ? `${envPrefix} ${agent.command}` : agent.command;
	}
	return joinCommandArgsWithEnv(agent.command, agent.args, agent.env);
}

export function parseAgentCommandText(commandText: string): AgentCommandPatch {
	const trimmed = commandText.trim();
	if (hasShellSyntax(trimmed)) {
		return { command: trimmed, args: [], env: {} };
	}
	return parseLaunchCommandString(commandText);
}

export function isAgentCommandPatchChanged(
	agent: AgentLaunchConfig,
	patch: AgentCommandPatch,
): boolean {
	return (
		patch.command !== agent.command ||
		patch.args.length !== agent.args.length ||
		patch.args.some((arg, index) => arg !== agent.args[index]) ||
		!areEnvMapsEqual(patch.env, agent.env ?? {})
	);
}

export function findLinkedAgent<TAgent extends AgentLaunchConfig>(
	agents: readonly TAgent[] | undefined,
	agentId: string | undefined,
): TAgent | null {
	if (!agents || !agentId) return null;
	// A built-in preset id names the provider; its roles share that id. A custom provider
	// shares Claude's id too, but only its own id may launch it.
	const byPreset = agents.filter(
		(agent) => agent.presetId === agentId && !agent.env?.[PROVIDER_KEY_ENV],
	);
	return (
		agents.find((agent) => agent.id === agentId) ??
		byPreset.find((agent) => !agent.parentId) ??
		byPreset[0] ??
		null
	);
}

export function resolvePresetLaunchCommands(
	preset: LinkedPresetLaunch,
	agents: readonly AgentLaunchConfig[] | undefined,
): string[] {
	const linkedAgent = findLinkedAgent(agents, preset.agentId);
	if (linkedAgent?.command.trim()) {
		return [getAgentCommandText(linkedAgent)];
	}
	return preset.commands;
}
