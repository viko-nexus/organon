import { useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset } from "@organon/chat/core";
import { ModelPicker } from "@organon/chat-ui/ModelPicker";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { useState } from "react";
import { useIsDarkTheme } from "renderer/assets/app-icons/preset-icons";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import {
	brainOptionPatch,
	brainPicker,
	brainProviderPatch,
} from "../../utils/brainPicker";

type Patch = Partial<
	Pick<
		AgentProfile,
		"provider" | "model" | "reasoningEffort" | "providerAccountId"
	>
>;

/** The Brain group's provider, model and effort on the shared `ModelPicker` (phase 23 step 7a). */
export function BrainPicker({
	agent,
	configs,
	onSave,
}: {
	agent: AgentProfile;
	configs: readonly Pick<
		HostAgentConfig,
		"id" | "presetId" | "label" | "env"
	>[];
	onSave: (patch: Patch) => void;
}) {
	const { t } = useLingui();
	const isDark = useIsDarkTheme();
	const [open, setOpen] = useState(false);
	const picker = brainPicker({
		configs,
		opensAsChat: (presetId) => Boolean(acpHarnessForPreset(presetId)),
		provider: agent.provider,
		model: agent.model,
		effort: agent.reasoningEffort,
		labels: {
			model: t({ message: "Model" }),
			defaultModel: t({ message: "Default" }),
			effort: t({ message: "Effort" }),
			defaultEffort: t({ message: "Default" }),
			defaultProvider: t({ message: "Default" }),
			unavailable: (value) => t({ message: `${value} (not available)` }),
		},
	});
	// No provider to pick and nothing to set: `ModelPicker` draws nothing, so show what the agent
	// runs on, as the Provider dropdown did.
	const nothingToPick =
		picker.agents.length < 2 && picker.configOptions.length === 0;
	return (
		<div className="flex items-center justify-between gap-4">
			<span className="text-sm">{t({ message: "Model" })}</span>
			{nothingToPick ? (
				<span className="text-sm text-muted-foreground">
					{t({ message: "Default" })}
				</span>
			) : (
				<ModelPicker
					// Its rows are not chat models, so none joins the chat picker's favorites.
					favorites={false}
					isDark={isDark}
					open={open}
					onOpenChange={setOpen}
					configOptions={picker.configOptions}
					onSelect={(configId, value) => {
						const patch = brainOptionPatch(configId, value);
						if (patch) onSave(patch);
					}}
					agentSwitcher={{
						currentPresetId:
							picker.agents.find((choice) => choice.key === picker.currentKey)
								?.presetId ?? picker.currentKey,
						currentKey: picker.currentKey,
						agents: picker.agents,
						onSwitch: (_presetId, model, _configId, key) =>
							onSave(brainProviderPatch(key, model)),
					}}
				/>
			)}
		</div>
	);
}
