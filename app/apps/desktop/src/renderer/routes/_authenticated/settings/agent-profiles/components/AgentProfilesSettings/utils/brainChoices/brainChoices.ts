import type { HostAgentConfig } from "@organon/host-service/settings";
import {
	getAgentEfforts,
	getAgentModelSupport,
} from "@organon/shared/agent-models";
import { PROVIDER_KEY_ENV } from "@organon/shared/provider-key";

type Config = Pick<
	HostAgentConfig,
	"id" | "presetId" | "label" | "parentId" | "env"
>;

/**
 * The Brain group's choices: providers are agent configs that open as a chat (custom providers
 * too), named by their label. A custom provider picks its own model, so it offers none.
 */
export function brainChoices(
	configs: readonly Config[],
	opensAsChat: (presetId: string) => boolean,
	providerId: string | null,
	model: string | null,
) {
	const providers = configs.filter(
		(config) => !config.parentId && opensAsChat(config.presetId),
	);
	const provider = providers.find((config) => config.id === providerId);
	const custom = Boolean(provider?.env[PROVIDER_KEY_ENV]);
	const presetId = provider && !custom ? provider.presetId : null;
	return {
		providers: providers.map(({ id, label }) => ({ id, label })),
		models: presetId ? (getAgentModelSupport(presetId)?.models ?? []) : [],
		efforts: presetId ? getAgentEfforts(presetId, model ?? undefined) : [],
	};
}
